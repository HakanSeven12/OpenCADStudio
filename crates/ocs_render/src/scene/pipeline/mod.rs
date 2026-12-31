mod gpu_memory;

/// The longest side, in pixels, the graphics device's textures and drawing
/// surfaces take, as the device reports it; 8192 (wgpu's default limit)
/// until the first drawn frame reads it.
pub static MAX_SURFACE_SIDE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(8192);
// WGSL has no includes. Compose one shared draw-order function (and the screen
// palette `resolve_bg` adapts by) into each 2D shader at compile time,
// including the sources used by shader validation tests.
macro_rules! draw_order_shader {
    ($file:literal) => {
        concat!(
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../src/shaders/draw_order.wgsl"
            )),
            "\n",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../src/shaders/dash_layout.wgsl"
            )),
            "\n",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../src/shaders/screen_palette.wgsl"
            )),
            "\n",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../src/shaders/text_halo.wgsl"
            )),
            "\n",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../src/shaders/gradient.wgsl"
            )),
            "\n",
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/shaders/", $file))
        )
    };
}

mod analytic_slots;
#[cfg(test)]
mod arena_prewarm_tests;
#[cfg(not(target_arch = "wasm32"))]
pub mod warm;
#[cfg(test)]
mod backdrop_tests;
#[cfg(test)]
mod mesh_append_tests;
#[cfg(test)]
mod mesh_edge_tests;
pub mod block_runs;
pub mod circle_gpu;
#[cfg(test)]
mod depth_tests;
pub mod device_capabilities;
pub mod ellipse_gpu;
pub mod face3d_gpu;
pub mod gpu_budget;
#[cfg(test)]
mod gpu_tests;
pub mod gpu_upload;
pub mod hatch_gpu;
#[cfg(test)]
mod hatch_dot_tests;
#[cfg(test)]
mod hatch_lod_reuse_tests;
#[cfg(test)]
mod hatch_gradient_tests;
#[cfg(test)]
mod hatch_tone_tests;
#[cfg(test)]
mod hatch_visual_style_tests;
#[cfg(test)]
mod idle_release_tests;
pub mod image_gpu;
pub mod live_map_gpu;
pub mod mesh_gpu;
#[cfg(test)]
mod paper_lineweight_tests;
#[cfg(test)]
mod see_through_tests;
#[cfg(test)]
mod selection_halo_tests;
#[cfg(test)]
mod text_highlight_depth_tests;
pub mod point_cloud_gpu;
pub mod point_gpu;
#[cfg(test)]
mod point_gpu_tests;
pub mod text_gpu;
pub mod text_set;
pub mod uniforms;
pub mod viewcube;
pub mod wipeout_gpu;
/// Persistent per-entity wire instance arena. Its indexed-storage and packed
/// adapters share the same patch/cull lifecycle across native, WebGPU, and
/// WebGL2.
pub mod wire_arena;
pub mod wire_gpu;
pub mod wire_lod;
#[cfg(test)]
mod wire_lod_gpu_tests;
#[cfg(test)]
mod wire_lod_tests;

use iced::wgpu;
use iced::{Rectangle, Size};

pub use circle_gpu::{CircleGpu, CircleInstance};
pub use ellipse_gpu::{EllipseGpu, EllipseInstance};
pub use face3d_gpu::Face3DGpu;
pub use image_gpu::ImageGpu;
pub use uniforms::Uniforms;
pub use viewcube::ViewCubePipeline;
pub use wipeout_gpu::WipeoutGpu;
pub use wire_gpu::{BlockWireGpu, WireGpu};

use crate::scene::model::hatch_model::HatchModel;
use crate::scene::model::image_model::ImageModel;
use crate::scene::model::mesh_model::{MeshList, MeshLodSet};
use crate::display::wire_model::WireModel;

/// Worst-case raster depth bias (in 24-bit quanta, toward the camera) block
/// text is required to clear. The wipeout pipeline currently carries no bias
/// (a raster bias can jump a block's narrow depth band and erase its
/// foreground), so this is a safety budget: the block-text regression asserts
/// a larger margin over whatever bias the pipeline could reintroduce.
pub const WIPEOUT_DEPTH_BIAS_QUANTA: i32 = 2;

/// One group's outline: its run of a vertex buffer many groups share.
struct SilhouetteChunk {
    vertex_buffer: wgpu::Buffer,
    vertices: std::ops::Range<u32>,
    instance_buffer: wgpu::Buffer,
    instance_count: u32,
}

/// The largest part, in pixels across, that draws no silhouette.
const SILHOUETTE_MIN_PIXELS: f32 = 4.0;
/// A part whose outline has more points than this draws only those half a
/// pixel tells apart.
const SILHOUETTE_THIN_POINTS: usize = 512;

/// The size a part must pass to draw its silhouette, where one pixel shows
/// `world_per_pixel`: smaller, its edges cover it, and an assembly's
/// thousands of bolts took their outlines from every triangle at each step
/// of an orbit. It halves as the zoom doubles, so a zoom between two such
/// steps finds no outline anew. Zero (every part) in a perspective view,
/// where a pixel shows more the farther it looks.
pub fn silhouette_min_size(world_per_pixel: f32, view_rot: &glam::Mat4) -> f32 {
    let parallel = view_rot.row(3).truncate() == glam::Vec3::ZERO;
    if !parallel || !world_per_pixel.is_normal() || world_per_pixel < 0.0 {
        return 0.0;
    }
    SILHOUETTE_MIN_PIXELS * world_per_pixel.log2().floor().exp2()
}

/// See [`SilhouetteRegion::key`]: the reach, the cell and the direction of the screen's x axis.
pub type SilhouetteRegionKey = (u64, [i64; 2], [i32; 3]);

/// The part of a parallel view whose silhouettes are kept: the screen and about as much again
/// around it, in steps of half a screen, so a short pan finds no outline anew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilhouetteRegion {
    axes: [glam::DVec3; 2],
    /// A power of two no smaller than half the screen.
    reach: f64,
    /// The screen's centre, in halves of `reach`.
    cell: [i64; 2],
}

impl SilhouetteRegion {
    /// None (everything) in a perspective view.
    pub fn new(view_rot: &glam::Mat4, eye: glam::DVec3) -> Option<Self> {
        if view_rot.row(3).truncate() != glam::Vec3::ZERO {
            return None;
        }
        let rows = [view_rot.row(0).as_dvec4(), view_rot.row(1).as_dvec4()];
        let sizes = rows.map(|row| row.truncate().length());
        if !sizes.iter().all(|size| size.is_normal()) {
            return None;
        }
        let axes = [rows[0].truncate() / sizes[0], rows[1].truncate() / sizes[1]];
        let reach = (1.0 / sizes[0].min(sizes[1])).log2().ceil().exp2();
        let cell = [0, 1].map(|k| {
            let centre = axes[k].dot(eye) - rows[k].w / sizes[k];
            (centre / (reach * 0.5)).floor() as i64
        });
        Some(Self { axes, reach, cell })
    }

    /// What tells two regions of one view direction apart. The screen's own direction is part of
    /// it: a view twisted about its centre keeps the cell, and its corners reach new parts.
    pub fn key(region: Option<Self>) -> SilhouetteRegionKey {
        region.map_or_else(Default::default, |r| {
            // Coarse, so the rounding of a zoom step is no twist.
            (r.reach.to_bits(), r.cell, (r.axes[0] * 256.0).round().as_ivec3().to_array())
        })
    }

    /// Whether any of the box of this centre and half size can be in it.
    fn holds(&self, centre: glam::DVec3, half: glam::DVec3) -> bool {
        let step = self.reach * 0.5;
        (0..2).all(|k| {
            let at = self.axes[k].dot(centre);
            // The boxes are kept in single precision.
            let around = self.axes[k].abs().dot(half) + centre.abs().max_element() * 1e-6;
            let cell = self.cell[k] as f64;
            at + around >= (cell - 2.0) * step && at - around <= (cell + 3.0) * step
        })
    }
}

#[cfg(test)]
mod silhouette_size_tests {
    use super::*;

    /// All the screen shows is in the region, wherever the view looks from; far off is not.
    #[test]
    fn the_silhouette_region_holds_the_screen_and_not_the_rest() {
        let bounds = iced::Rectangle { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        for target in [glam::DVec3::ZERO, glam::DVec3::new(512_345.6, 7_654_321.0, 80.0)] {
            for (yaw, pitch) in [(0.0, 1.5), (0.7, 0.4), (3.0, -0.9)] {
                let camera = Camera {
                    projection: Projection::Orthographic,
                    target,
                    rotation: glam::Quat::from_rotation_z(yaw) * glam::Quat::from_rotation_x(pitch),
                    ..Camera::default()
                };
                let uniforms = uniforms::Uniforms::new(&camera, bounds, false);
                let region = SilhouetteRegion::new(&uniforms.view_rot, uniforms.eye()).unwrap();
                let back = uniforms.view_rot.as_dmat4().inverse();
                let at = |x: f64, y: f64| uniforms.eye() + back.project_point3(glam::DVec3::new(x, y, 0.5));
                for (x, y) in [(0.0, 0.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                    assert!(region.holds(at(x, y), glam::DVec3::ZERO), "{x} {y}");
                }
                let small = glam::DVec3::splat(f64::from(uniforms.world_per_pixel));
                for (x, y) in [(9.0, 0.0), (-9.0, 0.0), (0.0, 9.0), (0.0, -9.0)] {
                    assert!(!region.holds(at(x, y), small), "{x} {y}");
                    let across = (at(x, y) - at(0.0, 0.0)).length();
                    assert!(region.holds(at(x, y), glam::DVec3::splat(across)), "{x} {y}");
                }
            }
        }
    }
    use crate::scene::view::camera::{Camera, Projection};

    /// A view twisted about its centre shows other parts in its corners; a small zoom does not.
    #[test]
    fn a_twisted_view_has_a_silhouette_region_of_its_own() {
        let bounds = iced::Rectangle { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        let mut camera = Camera { projection: Projection::Orthographic, ..Camera::default() };
        let key = |camera: &Camera| {
            let uniforms = uniforms::Uniforms::new(camera, bounds, false);
            SilhouetteRegion::key(SilhouetteRegion::new(&uniforms.view_rot, uniforms.eye()))
        };
        camera.rotation = glam::Quat::IDENTITY;
        let straight = key(&camera);
        camera.rotation = glam::Quat::from_rotation_z(0.7);
        let twisted = key(&camera);
        assert_eq!((straight.0, straight.1), (twisted.0, twisted.1), "one reach and cell");
        assert_ne!(straight, twisted);
        camera.distance *= 1.0001;
        assert_eq!(key(&camera), twisted);
    }

    #[test]
    fn a_part_a_few_pixels_wide_draws_no_silhouette_in_a_parallel_view() {
        let bounds = iced::Rectangle { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        let mut camera = Camera { projection: Projection::Orthographic, ..Camera::default() };
        let shown = |camera: &Camera| {
            let uniforms = uniforms::Uniforms::new(camera, bounds, false);
            let size = silhouette_min_size(uniforms.world_per_pixel, &uniforms.view_rot);
            (size, size / uniforms.world_per_pixel)
        };
        let (size, pixels) = shown(&camera);
        assert!(pixels > 2.0 && pixels <= 4.0, "{pixels} px");
        camera.distance *= 0.5;
        assert_eq!(shown(&camera).0, size * 0.5, "a closer view draws smaller parts");
        camera.projection = Projection::Perspective;
        assert_eq!(shown(&camera).0, 0.0, "every part in perspective");
    }
}

/// What a group's outline is found from.
enum SilhouetteOutline {
    /// The mesh's own sources, placed by the reference if one shows it.
    Shared(std::sync::Arc<MeshLodSet>, Option<crate::scene::model::silhouette::Placement>),
    /// Sources moved into place, where the reference stretches them unevenly.
    Moved(Vec<crate::scene::model::silhouette::SilhouetteSource>),
}

fn silhouette_generators(set: &MeshLodSet) -> &[crate::scene::model::mesh_model::CurvedGen] {
    set.instance_source.as_ref().map_or(set.curved_gens.as_slice(), |source| source.curved_gens.as_slice())
}

/// A part, known by where its generators lie, and the size of the cell in its own units.
type SilhouettePart = (usize, u64);
type CoarseSilhouette = std::sync::Arc<Vec<crate::scene::model::silhouette::SilhouetteSource>>;

struct SilhouetteSourceGroup {
    color: [f32; 4],
    /// The diagonal of the part's box as placed.
    size: f32,
    outline: SilhouetteOutline,
    /// The centre and half size of the box of each reference.
    boxes: Vec<(glam::DVec3, glam::DVec3)>,
    instance_buffers: Vec<(wgpu::Buffer, u32)>,
}

impl SilhouetteSourceGroup {
    /// Whether any of its references can be in the region.
    fn shown(&self, region: Option<SilhouetteRegion>) -> bool {
        region.is_none_or(|region| self.boxes.iter().any(|&(centre, half)| region.holds(centre, half)))
    }

    /// The part to read in place of the shared sources, where it has more triangles than the
    /// zoom of `find` can show and is drawn at all.
    fn coarse_part(&self, find: &SilhouetteFind) -> Option<SilhouettePart> {
        let SilhouetteOutline::Shared(set, placement) = &self.outline else { return None };
        let generators = silhouette_generators(set);
        let cell = find.cell();
        if cell <= 0.0 || self.size < find.min_size || !self.shown(find.region) {
            return None;
        }
        if generators.iter().map(|g| g.source.len()).sum::<usize>() <= SILHOUETTE_THIN_POINTS {
            return None;
        }
        let scale = placement.map_or(1.0, |p| p.scale());
        // Rounded, so turned references of one scale agree on it.
        let own = f64::from((cell / scale) as f32);
        Some((generators.as_ptr() as usize, own.to_bits()))
    }
}

/// What the outlines are found for: [`silhouette_min_size`], [`SilhouetteRegion`] and the view.
#[derive(Clone, Copy)]
struct SilhouetteFind {
    view: glam::DVec3,
    min_size: f32,
    region: Option<SilhouetteRegion>,
}

impl SilhouetteFind {
    /// Half a pixel; zero where every outline is drawn in full.
    fn cell(&self) -> f64 {
        f64::from(self.min_size / SILHOUETTE_MIN_PIXELS * 0.5)
    }
}

/// The sources as fine as one zoom shows, of the parts that have more triangles than that.
#[derive(Clone, Default)]
struct SilhouetteDetail {
    min_size: f32,
    parts: rustc_hash::FxHashMap<SilhouettePart, CoarseSilhouette>,
}

/// The outlines of `groups`, uploaded, and the coarser sources they were read from, which start
/// as `detail`.
fn find_silhouettes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    groups: &[SilhouetteSourceGroup],
    mut detail: SilhouetteDetail,
    find: SilhouetteFind,
) -> (SilhouetteDetail, Vec<SilhouetteChunk>) {
    use crate::scene::model::silhouette::SilhouetteSource;
    use crate::scene::pipeline::mesh_gpu::SilhouetteVertex;
    if detail.min_size != find.min_size {
        detail = SilhouetteDetail { min_size: find.min_size, ..Default::default() };
    }
    let mut wanted: rustc_hash::FxHashMap<SilhouettePart, usize> = Default::default();
    for (index, group) in groups.iter().enumerate() {
        if let Some(part) = group.coarse_part(&find).filter(|part| !detail.parts.contains_key(part)) {
            wanted.entry(part).or_insert(index);
        }
    }
    let wanted: Vec<(SilhouettePart, usize)> = wanted.into_iter().collect();
    let coarsen = |&(part, index): &(SilhouettePart, usize)| {
        let SilhouetteOutline::Shared(set, _) = &groups[index].outline else { return None };
        let own = f64::from_bits(part.1);
        let sources = silhouette_generators(set).iter().map(|g| g.source.coarser(own)).collect();
        Some((part, std::sync::Arc::new(sources)))
    };
    let outline = |group: &SilhouetteSourceGroup, detail: &SilhouetteDetail| -> Vec<SilhouetteVertex> {
        let mut points = Vec::new();
        if group.size < find.min_size || !group.shown(find.region) {
            return Vec::new();
        }
        let view = find.view.to_array();
        match &group.outline {
            SilhouetteOutline::Moved(sources) => {
                points.extend(sources.iter().flat_map(|source| source.outline(view)));
            }
            SilhouetteOutline::Shared(set, placement) => {
                let mut add = |source: &SilhouetteSource| {
                    points.extend(match placement {
                        Some(placement) => source.outline_placed(view, placement),
                        None => source.outline(view),
                    });
                };
                match group.coarse_part(&find).and_then(|part| detail.parts.get(&part)) {
                    Some(sources) => sources.iter().for_each(&mut add),
                    None => silhouette_generators(set).iter().for_each(|g| add(&g.source)),
                }
            }
        }
        // A threaded bolt a few pixels across has thousands of points.
        if find.min_size > 0.0 && points.len() > SILHOUETTE_THIN_POINTS {
            points = crate::scene::model::silhouette::thin_outline(points, find.cell());
        }
        points
            .into_iter()
            .map(|[x, y, z]| {
                let high = [x as f32, y as f32, z as f32];
                SilhouetteVertex {
                    position: high,
                    color: group.color,
                    position_low: [
                        (x - f64::from(high[0])) as f32,
                        (y - f64::from(high[1])) as f32,
                        (z - f64::from(high[2])) as f32,
                    ],
                }
            })
            .collect()
    };
    #[cfg(not(target_arch = "wasm32"))]
    let outlines: Vec<_> = {
        use rayon::prelude::*;
        let made: Vec<_> = wanted.par_iter().with_max_len(1).filter_map(coarsen).collect();
        detail.parts.extend(made);
        groups.par_iter().map(|group| outline(group, &detail)).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let outlines: Vec<_> = {
        let made: Vec<_> = wanted.iter().filter_map(coarsen).collect();
        detail.parts.extend(made);
        groups.iter().map(|group| outline(group, &detail)).collect()
    };

    // The groups follow one another in as few buffers as the device allows: one of its own for
    // each of a thousand took as long as finding the outlines.
    let max_vertices =
        gpu_budget::buffer_budget(device) / std::mem::size_of::<SilhouetteVertex>() / 2 * 2;
    let mut chunks = Vec::new();
    if max_vertices < 2 {
        return (detail, chunks);
    }
    let total: usize = outlines.iter().map(Vec::len).sum();
    let mut packed: Vec<SilhouetteVertex> = Vec::with_capacity(total.min(max_vertices));
    let mut runs: Vec<(usize, std::ops::Range<u32>)> = Vec::new();
    let mut flush = |packed: &mut Vec<SilhouetteVertex>, runs: &mut Vec<(usize, std::ops::Range<u32>)>| {
        if packed.is_empty() {
            return;
        }
        let vertex_buffer = gpu_upload::upload_buffer(
            device,
            queue,
            "mesh.silhouette.vbuf",
            packed,
            wgpu::BufferUsages::VERTEX,
        );
        for (index, vertices) in runs.drain(..) {
            for (instance_buffer, instance_count) in &groups[index].instance_buffers {
                chunks.push(SilhouetteChunk {
                    vertex_buffer: vertex_buffer.clone(),
                    vertices: vertices.clone(),
                    instance_buffer: instance_buffer.clone(),
                    instance_count: *instance_count,
                });
            }
        }
        packed.clear();
    };
    for (index, outline) in outlines.iter().enumerate() {
        let mut rest = &outline[..outline.len() / 2 * 2];
        while !rest.is_empty() {
            if packed.len() == max_vertices {
                flush(&mut packed, &mut runs);
            }
            let (now, later) = rest.split_at(rest.len().min(max_vertices - packed.len()));
            let start = packed.len() as u32;
            packed.extend_from_slice(now);
            runs.push((index, start..packed.len() as u32));
            rest = later;
        }
    }
    flush(&mut packed, &mut runs);
    (detail, chunks)
}

/// See `silhouette_key` of [`Pipeline`]: the meshes, their content, the view direction, the
/// smallest size and the region drawn, and whether any are.
pub type SilhouetteKey = (usize, u64, [u32; 3], u32, SilhouetteRegionKey, bool);

const NO_SILHOUETTE_KEY: SilhouetteKey =
    (usize::MAX, u64::MAX, [u32::MAX; 3], u32::MAX, (0, [0; 2], [0; 3]), false);

/// Outlines being found off the render path, for a view that zooms or slides meanwhile.
struct SilhouetteJob {
    key: SilhouetteKey,
    source_key: (usize, usize, u64),
    thread: std::thread::JoinHandle<(SilhouetteDetail, Vec<SilhouetteChunk>)>,
}

/// Outlines being found on threads, and when the last were: the app keeps drawing frames until
/// they are on screen.
static SILHOUETTES_IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static SILHOUETTES_LANDED_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether outlines are being found or have just been.
pub fn silhouettes_pending() -> bool {
    use std::sync::atomic::Ordering::Acquire;
    SILHOUETTES_IN_FLIGHT.load(Acquire) > 0 || {
        let landed = SILHOUETTES_LANDED_AT.load(Acquire);
        landed != 0 && wire_lod::frame_clock().saturating_sub(landed) < 300
    }
}

/// Counts a thread in [`silhouettes_pending`] until it ends, however it does.
struct SilhouetteFlight;

impl SilhouetteFlight {
    fn new() -> Self {
        SILHOUETTES_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Self
    }
}

impl Drop for SilhouetteFlight {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering::{AcqRel, Release};
        SILHOUETTES_LANDED_AT.store(wire_lod::frame_clock().max(1), Release);
        SILHOUETTES_IN_FLIGHT.fetch_sub(1, AcqRel);
    }
}

/// Outlines found faster than this are found within the frame.
const SLOW_SILHOUETTES: std::time::Duration = std::time::Duration::from_millis(4);

/// Whether the outlines of `shown` still lie right in the view of `key`: only the zoom or the
/// place it looks at is another, so they are at worst coarse or missing at the border.
fn silhouettes_hold(shown: &SilhouetteKey, key: &SilhouetteKey) -> bool {
    (shown.0, shown.1, shown.2, shown.5) == (key.0, key.1, key.2, key.5)
}
use device_capabilities::DeviceCapabilities;

/// MSAA sample count for the main drawing pipelines.
///
/// Defaults to 4. `OCS_MSAA=1` (or `4`) overrides it at startup so low-end
/// integrated GPUs, which are fill-rate and bandwidth bound, can trade edge
/// smoothing for frame time and GPU memory. With 1 the scene renders straight
/// into the resolve texture and the resolve pass is skipped. Only 1 and 4 are
/// accepted: WebGPU guarantees just those counts for `Bgra8Unorm` and
/// `Depth24PlusStencil8`; 2 and 8 need `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES`,
/// which the device is not requested with.
pub fn msaa_samples() -> u32 {
    *MSAA_SAMPLES.get_or_init(|| msaa_samples_for(None))
}

static MSAA_SAMPLES: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

/// Fix [`msaa_samples`] from the GPU, before the first pipeline is built.
pub fn init_msaa_samples(device: &wgpu::Device) {
    let info = device.adapter_info();
    MSAA_SAMPLES.get_or_init(|| msaa_samples_for(Some(&info)));
}

fn msaa_samples_for(info: Option<&wgpu::AdapterInfo>) -> u32 {
    let n = match std::env::var("OCS_MSAA").ok() {
        Some(value) => msaa_samples_from(Some(&value)),
        None if info.is_some_and(skips_empty_resolve) => 1,
        None => 4,
    };
    crate::perf_record!("[perf] msaa samples={n}");
    n
}

/// Qualcomm's Vulkan driver (Adreno) skips the resolve of a render pass that
/// has no draw calls, and the scene and the ViewCube resolve in one: their
/// drawing never reached the screen (#5022). They draw single-sampled there.
fn skips_empty_resolve(info: &wgpu::AdapterInfo) -> bool {
    info.backend == wgpu::Backend::Vulkan
        && (info.vendor == 0x5143 || info.name.to_ascii_lowercase().contains("adreno"))
}

/// The sample count an `OCS_MSAA` value asks for: 1 or 4, and 4 for any
/// other value or none.
fn msaa_samples_from(value: Option<&str>) -> u32 {
    value
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|n| matches!(n, 1 | 4))
        .unwrap_or(4)
}
const SHADOW_MAP_SIZE: u32 = 2048;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MeshHighlightKind {
    Selected,
    Hover,
}

#[derive(Clone, Copy)]
struct MeshResidentRange {
    chunk: usize,
    dynamic: bool,
    index_start: u32,
    index_count: u32,
    transparent: bool,
    instance_start: u32,
    instance_count: u32,
}

#[derive(Clone, Copy)]
struct MeshHighlightDraw {
    range: MeshResidentRange,
    kind: MeshHighlightKind,
}

/// GPU data for a stable bucket of regular highlight wires. Membership is
/// compared exactly, rather than by hash, before buffers can be reused.
struct HighlightWireChunk {
    members: Vec<usize>,
    gpu: Vec<WireGpu>,
    bytes: usize,
}

/// The name of the wire with all edges of a highlighted solid: this before
/// its handle. A wire of one picked part has the bare handle.
pub(in crate::scene) const MESH_EDGE_PREFIX: &str = "mesh-edge:";

/// Highlighted lines on the GPU, by the pipeline that draws them.
#[derive(Clone, Default)]
struct HighlightLines {
    wires: Vec<WireGpu>,
    blocks: Vec<BlockWireGpu>,
    circles: Vec<CircleGpu>,
    ellipses: Vec<EllipseGpu>,
}

impl HighlightLines {
    fn is_empty(&self) -> bool {
        self.wires.is_empty()
            && self.blocks.is_empty()
            && self.circles.is_empty()
            && self.ellipses.is_empty()
    }
}

// GPU buffers for committed selection survive transient box-preview changes.
struct SelectedHighlightGpuCache {
    wire_id: u64,
    depth_generation: u64,
    tint: Option<[u32; 4]>,
    selected: rustc_hash::FxHashSet<document::Handle>,
    annotation: std::sync::Arc<Vec<WireModel>>,
    wires: Vec<WireGpu>,
    blocks: Vec<BlockWireGpu>,
    solid_edges: HighlightLines,
    circles: Vec<CircleGpu>,
    ellipses: Vec<EllipseGpu>,
    text: Vec<text_gpu::TextGpu>,
    block_text: Vec<text_gpu::BlockTextGpu>,
}

// Cached hover-half text highlight uploads, keyed by the render-side hover
// identity (generations + wire content + depth generation, annotation source
// pointer). The hover half of the xray overlay re-emits on every rollover /
// marquee tick; without this cache every tick re-copied every glyph vertex of
// the hovered set and re-uploaded it, scaling with hovered text size.
struct HoverTextGpuCache {
    key: (u64, u64),
    text: Vec<text_gpu::TextGpu>,
    block_text: Vec<text_gpu::BlockTextGpu>,
}

/// How high in the draw order the see-through lines and fills of a view reach:
/// [`NOTHING_SEE_THROUGH`] without any.
struct SeeThrough {
    /// Of the view's lines and of its overlay's, for the content (its id and
    /// the draw order's) they were found in.
    wires: [Option<((u64, u64), f32)>; 2],
    faces: f32,
    hatches: f32,
}

/// Below every place in the draw order.
const NOTHING_SEE_THROUGH: f32 = -1.0e30;

impl Default for SeeThrough {
    fn default() -> Self {
        Self { wires: [None; 2], faces: NOTHING_SEE_THROUGH, hatches: NOTHING_SEE_THROUGH }
    }
}

impl SeeThrough {
    fn top_line(&self) -> f32 {
        self.wires.iter().flatten().map(|(_, top)| *top).fold(self.faces, f32::max)
    }
}

pub struct Pipeline {
    gpu_error_epoch: usize,
    background_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_plain_pipeline: wgpu::RenderPipeline,
    wire_pipeline: wgpu::RenderPipeline,
    /// `wire_pipeline` for the see-through lines, drawn after the text.
    wire_see_through_pipeline: wgpu::RenderPipeline,
    /// `wire_pipeline` for the selection pass: [`SELECTION_PULL`].
    wire_selection_pipeline: wgpu::RenderPipeline,
    /// The drawing's plain points: the layout of their glyph, the pipelines
    /// that match the wires' three, and what this slot draws of them.
    pub(in crate::scene) point_glyph_bgl: wgpu::BindGroupLayout,
    point_pipeline: wgpu::RenderPipeline,
    point_selection_pipeline: wgpu::RenderPipeline,
    point_xray_pipeline: wgpu::RenderPipeline,
    pub(in crate::scene) points: point_gpu::PointPass,
    circle_pipeline: wgpu::RenderPipeline,
    circle_see_through_pipeline: wgpu::RenderPipeline,
    circle_selection_pipeline: wgpu::RenderPipeline,
    ellipse_pipeline: wgpu::RenderPipeline,
    ellipse_see_through_pipeline: wgpu::RenderPipeline,
    ellipse_selection_pipeline: wgpu::RenderPipeline,
    block_wire_pipeline: wgpu::RenderPipeline,
    block_wire_see_through_pipeline: wgpu::RenderPipeline,
    /// The two above for a run of batches; `None` where the device has none.
    block_run_pipelines: Option<[wgpu::RenderPipeline; 2]>,
    /// `block_wire_pipeline` for the selection pass: [`SELECTION_PULL`].
    block_wire_selection_pipeline: wgpu::RenderPipeline,
    /// Stamps clip-boundary polygons into the stencil buffer (viewports + XCLIP).
    clip_mask_pipeline: wgpu::RenderPipeline,
    /// Black-fragment variant of `wire_pipeline` for 3D mesh outline edges in
    /// filled render modes.
    wire_black_pipeline: wgpu::RenderPipeline,
    block_wire_black_pipeline: wgpu::RenderPipeline,
    /// Same shader as wire_pipeline but depth_compare=Greater, depth_write_enabled=false.
    /// Used to draw ghost copies of selected wires through occluding geometry.
    wire_xray_pipeline: wgpu::RenderPipeline,
    /// Sample-count-one preview pipeline composited after the cached scene blit.
    wire_preview_overlay_pipeline: wgpu::RenderPipeline,
    /// Sample-count-one twins of the block-wire / circle / ellipse / glyph
    /// pipelines, so previews holding those also stay in the direct overlay.
    block_wire_preview_overlay_pipeline: wgpu::RenderPipeline,
    circle_preview_overlay_pipeline: wgpu::RenderPipeline,
    ellipse_preview_overlay_pipeline: wgpu::RenderPipeline,
    text_preview_overlay_pipeline: wgpu::RenderPipeline,
    pub(in crate::scene) preview_overlay_direct: bool,
    circle_xray_pipeline: wgpu::RenderPipeline,
    ellipse_xray_pipeline: wgpu::RenderPipeline,
    block_wire_xray_pipeline: wgpu::RenderPipeline,
    /// Layout for the per-wire `WireConst` storage buffer (group 1 of the wire /
    /// xray pipelines). `Some` on any storage-capable device; `None` in packed
    /// compatibility mode. Passed to `WireGpu::from_run` / `from_batch`.
    pub wire_const_bgl: Option<wgpu::BindGroupLayout>,
    block_wire_const_bgl: wgpu::BindGroupLayout,
    /// Which block-wire pipeline was built. Decides whether a definition's
    /// segments go to a vertex buffer six times over or to a storage buffer
    /// once.
    block_wire_mode: wire_gpu::WirePipelineMode,
    wipeout_pipeline: wgpu::RenderPipeline,
    /// Capability-selected hatch renderer. Storage and texture transports are
    /// private backends behind one upload/LOD/draw lifecycle.
    hatch_gpu: hatch_gpu::HatchGpu,
    /// Hatches with transparency, drawn after the wires so the lines behind
    /// them show through the blend instead of failing the depth test.
    hatch_translucent_gpu: hatch_gpu::HatchGpu,
    image_pipeline: wgpu::RenderPipeline,
    live_map_pipeline: live_map_gpu::LiveMapPipeline,
    point_cloud_pipeline: wgpu::RenderPipeline,
    /// SDF text-quad pipeline (Phase 2b): draws per-glyph quads sampling the
    /// shared glyph atlas. Fed only when `OCS_TEXT_SDF` is set (else no verts).
    text_pipeline: wgpu::RenderPipeline,
    block_text_pipeline: wgpu::RenderPipeline,
    /// The texts below the highest see-through line or fill, drawn before it.
    text_under_pipeline: wgpu::RenderPipeline,
    block_text_under_pipeline: wgpu::RenderPipeline,
    /// Depth-independent variant used by selection / rollover highlighting.
    text_highlight_pipeline: wgpu::RenderPipeline,
    block_text_highlight_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    mesh_plain_pipeline: wgpu::RenderPipeline,
    /// Depth-write-disabled variant of `mesh_pipeline` for non-opaque solids.
    mesh_transparent_pipeline: wgpu::RenderPipeline,
    mesh_plain_transparent_pipeline: wgpu::RenderPipeline,
    mesh_selected_pipeline: wgpu::RenderPipeline,
    mesh_plain_selected_pipeline: wgpu::RenderPipeline,
    mesh_hover_pipeline: wgpu::RenderPipeline,
    mesh_plain_hover_pipeline: wgpu::RenderPipeline,
    /// Wireframe variant of the mesh pipeline (LineList topology, same
    /// vertex layout / shader). Used when the active render mode is
    /// Wireframe 2D or Wireframe 3D so 3D solids draw as their
    /// triangle edges instead of filled faces.
    mesh_wireframe_pipeline: wgpu::RenderPipeline,
    /// Edge pipeline that forces black, for the edge overlay in filled modes.
    mesh_edge_black_pipeline: wgpu::RenderPipeline,
    /// HiddenLine's occluded edges: only where something nearer is drawn
    /// (`Greater`, no depth write), dashed in screen space.
    mesh_occluded_pipeline: wgpu::RenderPipeline,
    silhouette_pipeline: wgpu::RenderPipeline,
    silhouette_black_pipeline: wgpu::RenderPipeline,
    /// Depth-only variant of the mesh pipeline (TriangleList, no color
    /// writes, writes depth). Used in HiddenLine mode so 3D solids
    /// occlude wires behind them without painting visible pixels.
    mesh_depth_pipeline: wgpu::RenderPipeline,
    mesh_plain_depth_pipeline: wgpu::RenderPipeline,
    mesh_material_bgl: wgpu::BindGroupLayout,
    mesh_default_material_bind_group: wgpu::BindGroup,
    mesh_default_material_memory: mesh_gpu::MaterialMemory,
    face3d_pipeline: wgpu::RenderPipeline,
    block_face3d_pipeline: wgpu::RenderPipeline,
    /// Depth-only variant of the face3d pipeline (no color writes,
    /// writes depth). Paired with `mesh_depth_pipeline` for HiddenLine.
    face3d_depth_pipeline: wgpu::RenderPipeline,
    block_face3d_depth_pipeline: wgpu::RenderPipeline,
    /// See-through 3-D faces: colour without depth.
    face3d_see_through_pipeline: wgpu::RenderPipeline,
    block_face3d_see_through_pipeline: wgpu::RenderPipeline,
    /// The 3-D faces in `mesh_depth_view`, beside the filled meshes.
    face3d_occluder_pipeline: wgpu::RenderPipeline,
    block_face3d_occluder_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    frame_bgl: wgpu::BindGroupLayout,
    uniform_bind_group: wgpu::BindGroup,
    /// The selection overlay's copy of the frame uniforms: transparency on,
    /// so a translucent highlight colour shows, and lines widened.
    selection_uniform_buffer: wgpu::Buffer,
    selection_uniform_bind_group: wgpu::BindGroup,
    shadow_uniform_bind_group: wgpu::BindGroup,
    /// The frame group for the pass that writes `mesh_depth_view`: the same,
    /// but with a placeholder at the mesh depth slot, which a pass cannot
    /// sample while it draws into it.
    mesh_depth_bind_group: wgpu::BindGroup,
    /// The depth of the filled meshes and 3-D faces alone, one sample per
    /// pixel, written before any 2D is drawn. 2D behind it is not drawn,
    /// whatever its draw order (`behind_meshes` in draw_order.wgsl).
    mesh_depth_texture: wgpu::Texture,
    mesh_depth_view: wgpu::TextureView,
    /// Whether the visual style draws faces opaque. See-through faces leave
    /// what is behind them visible, so they hide no 2D.
    meshes_hide_2d: bool,
    /// Whether transparency is displayed. Without it a see-through 3-D face is
    /// drawn opaque, and hides what is behind it.
    transparency_shown: bool,
    /// The mesh depth target can be copied out (`COPY_SRC`): set on the
    /// headless pipeline of a device that copies depth
    /// ([`MultiPipeline::enable_mesh_depth_copy`]).
    mesh_depth_copy: bool,
    mesh_occluder_pipeline: wgpu::RenderPipeline,
    mesh_plain_occluder_pipeline: wgpu::RenderPipeline,
    /// How much of the draw order this viewport keeps: `[share, 0, 0, 0]`,
    /// set by [`Pipeline::set_draw_order_share`] (`draw_order_share` in
    /// draw_order.wgsl).
    draw_order_buffer: wgpu::Buffer,
    background_texture: wgpu::Texture,
    environment_texture: wgpu::Texture,
    background_sampler: wgpu::Sampler,
    background_source_id: usize,
    environment_source_id: usize,
    /// The shadow depth target, allocated only while this viewport actually
    /// casts shadows. `SHADOW_MAP_SIZE` squared at `Depth32Float` is 16 MiB,
    /// and every slot used to hold one whether or not its visual style enabled
    /// shadows — 128 MiB across eight viewports, none of it ever sampled.
    shadow_full: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// Bound at the frame group's shadow slot while `shadow_full` is `None`.
    /// The binding must be filled for the layout to be satisfied, but nothing
    /// samples it when shadows are off, so 1x1 is the whole requirement.
    _shadow_fallback_texture: wgpu::Texture,
    shadow_fallback_view: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    shadow_enabled: bool,
    wipeout_bgl1: wgpu::BindGroupLayout,
    image_bgl1: wgpu::BindGroupLayout,
    /// Group-1 layout for the text pipeline (atlas texture + sampler).
    text_atlas_bgl: wgpu::BindGroupLayout,
    /// GPU glyph atlas (texture + sampler + bind group). Rebuilt when the shared
    /// CPU atlas revision advances (new glyphs baked, growth, or reset). `None`
    /// until the first text upload.
    text_atlas_gpu: Option<std::sync::Arc<text_gpu::TextAtlasGpu>>,
    text_atlas_revision: u64,
    /// Glyph-quad vertices for the frame, split at whole glyph boundaries.
    text_gpu: Vec<text_gpu::TextChunkGpu>,
    block_text_gpu: Vec<text_gpu::BlockTextGpu>,
    block_text_highlight_gpu: Vec<text_gpu::BlockTextGpu>,
    /// Tinted glyph quads of just the selected / hovered text, drawn over the
    /// base text pass so a selection / rollover recolours the glyphs (the text
    /// analogue of the selected-wire xray overlay). Rebuilt on selection change.
    text_highlight_gpu: Vec<text_gpu::TextGpu>,
    /// Live grip-drag / command-preview SDF glyph quads. The base text buffer
    /// only re-uploads on a geometry-epoch change, but a grip drag hides the
    /// dragged entity from the base wire set and shows it as a per-frame
    /// overlay — so its glyphs ride here, re-uploaded every frame like
    /// `gpu_preview_wires`, or the dragged text vanishes until release re-tesses
    /// it back into the base set (issue #316).
    pub(in crate::scene) text_preview_gpu: Vec<text_gpu::TextGpu>,
    /// The view the fills' visibility masks were last worked out for
    /// ([`Pipeline::compute_hatch_lod`]).
    hatch_lod_view: Option<HatchLodView>,
    /// Per-frame silhouette line lists from the kernel mesh and current view.
    silhouette_chunks: Vec<SilhouetteChunk>,
    silhouette_source_key: (usize, usize, u64),
    silhouette_source_groups: std::sync::Arc<Vec<SilhouetteSourceGroup>>,
    silhouette_detail: SilhouetteDetail,
    /// Finding the outlines of this drawing once held a frame up for `SLOW_SILHOUETTES`.
    silhouettes_slow: bool,
    silhouette_job: Option<SilhouetteJob>,
    /// Last requested render size (the full viewport rect, in pixels). The
    /// geometry passes render at this size; the blit UV is scaled by
    /// `depth_texture_size / alloc_size` so it samples only the filled region.
    depth_texture_size: Size<u32>,
    pub(in crate::scene) viewport: Option<crate::scene::view::render::PhysicalViewport>,
    /// Actual allocated size of the depth / MSAA / resolve textures. Rounded
    /// up from the requested size to a coarse grid so a divider drag (which
    /// changes the pane size a few pixels every frame) doesn't recreate these
    /// textures every frame. Recreation is what hangs the ANGLE → D3D11 path
    /// on Windows-Firefox (issue #191); grow-only bucketing makes it rare.
    alloc_size: Size<u32>,
    /// The slot gave back only its render targets and kept its uploads
    /// ([`Pipeline::release_render_targets`]): it can hold neither targets
    /// nor an arena and still hold memory. Cleared by
    /// [`Pipeline::release_heavy_resources`].
    pub(in crate::scene) targets_released: bool,
    depth_view: wgpu::TextureView,
    /// 4× MSAA color buffer for the main drawing passes.
    msaa_view: wgpu::TextureView,
    /// Single-sample texture that receives the MSAA resolve result.
    resolve_view: wgpu::TextureView,
    /// The final wire/text highlight pass can be composited over the cached 2D drawing.
    wire_highlight_target: Option<HaloTargets>,
    /// The solids' own mask and halo, while lines are highlighted with them.
    wire_highlight_solids: Option<HaloTargets>,
    wire_highlight_dirty: bool,
    /// Pipeline + resources for blitting the resolve texture to the surface target.
    blit_pipeline: wgpu::RenderPipeline,
    /// Composites the highlight overlay as a halo around the objects.
    glow_pipeline: wgpu::RenderPipeline,
    /// The highlight is a halo (SELECTIONEFFECT 1), not the objects drawn
    /// in its colour; set by `upload_halo`.
    halo_glow: std::sync::atomic::AtomicBool,
    halo_tiles_pipeline: wgpu::RenderPipeline,
    halo_rows_pipeline: wgpu::RenderPipeline,
    halo_bake_pipeline: wgpu::RenderPipeline,
    blit_bind_group_layout: wgpu::BindGroupLayout,
    glow_bind_group_layout: wgpu::BindGroupLayout,
    blit_sampler: wgpu::Sampler,
    halo_sampler: wgpu::Sampler,
    blit_bind_group: wgpu::BindGroup,
    /// UV transform (offset + scale) consumed by the blit shader so a
    /// partially off-canvas viewport still composites the right portion of
    /// its resolve texture to the visible portion of the surface.
    blit_uniform_buffer: wgpu::Buffer,
    /// Cached texture format (needed to recreate MSAA / depth textures on resize).
    surface_format: wgpu::TextureFormat,
    /// The resident wire batches, shared by `std::sync::Arc` with every other
    /// pipeline slot rendering the *same* `wire_content_id` (see
    /// `MultiPipeline::wire_buffer_cache`). A `wgpu::Buffer` is internally
    /// ref-counted, so N paper viewports (or Model tiles) drawing one identical
    /// resident set hold one copy of the GPU vertex buffers between them —
    /// their camera uniforms + scissor stay per-slot, only the geometry is
    /// deduplicated. Never mutated in place; an arena-backed slot may also
    /// replace this thin draw-range list on camera changes without touching the
    /// shared resident buffer.
    pub gpu_wires: std::sync::Arc<Vec<WireGpu>>,
    pub gpu_circles: std::sync::Arc<Vec<CircleGpu>>,
    pub gpu_ellipses: std::sync::Arc<Vec<EllipseGpu>>,
    pub gpu_block_wires: std::sync::Arc<Vec<BlockWireGpu>>,
    /// The levels of detail this view draws its block batches at.
    pub block_lod: wire_lod::BlockLodChoice,
    /// Persistent per-entity wire instance arena (capability-selected format).
    /// When active, `gpu_wires` is a thin wrapper over this arena's buffers and an
    /// edit patches one entity's slab in place instead of rebuilding every wire.
    pub wire_arena: Option<wire_arena::PersistentWireArena>,
    /// Second arena for the mesh/solid EDGE wires (drawn with the mesh-edge skip /
    /// black treatment); the resident set is split into this + `wire_arena` so
    /// both patch incrementally. Shares `wire_arena_id`.
    pub wire_arena_mesh: Option<wire_arena::PersistentWireArena>,
    /// Chunked resident buffers for whichever arena partition exceeded one
    /// GPU buffer. `Some(false)` = regular wires, `Some(true)` = mesh edges.
    pub wire_arena_fallback: std::sync::Arc<Vec<WireGpu>>,
    pub wire_arena_fallback_kind: Option<bool>,
    pub wire_arena_fallback_handles: rustc_hash::FxHashSet<document::Handle>,
    /// The Model content id both arenas currently mirror (`u64::MAX` = none).
    pub wire_arena_id: u64,
    /// The wire buffers this slot draws are an earlier slot's arena (the same
    /// content in another viewport), not its own.
    pub wire_borrowed: bool,
    /// The draw-depth generation the arenas' slabs baked. A patch rewrites
    /// only the changed entities, so after a full depth rebuild the arenas
    /// have to be rebuilt instead of patched.
    pub wire_arena_depth_generation: u64,
    /// The arena was copied from another slot's: its analytical uploads and
    /// handle index are built in full, as for one taken from the pool.
    pub wire_arena_adopted: bool,
    /// Persistent overlay const buffers for dense-entity highlights, one per
    /// (arena, tint). See [`wire_arena::DenseHighlightConst`] — these replace
    /// the full `consts_cpu` clone + upload `highlight_dense` used to do on
    /// every selection change when a dense entity was highlighted.
    pub dense_highlight_consts: Vec<wire_arena::DenseHighlightConst>,
    /// Handles that contributed to this slot's retained analytical uploads.
    pub partition_contributors: wire_arena::ContributorSet,
    /// Where each reference's analytical instances sit in the uploads above, so
    /// a move can overwrite them in place. `None` until a full upload recorded them.
    pub analytic_slots: Option<analytic_slots::AnalyticSlots>,
    /// The draw-depth generation those uploads baked. A full depth rebuild
    /// reassigns every label, so they stop being reusable when it moves.
    pub partition_depth_generation: u64,
    /// Last content/camera/viewport tuple used to derive visible instance
    /// ranges from the resident arena.
    pub wire_cull_key: (u64, u64, u32, u32),
    pub wire_cull_view: Option<wire_arena::WireCullView>,
    /// View/source keys for CPU visibility passes.
    pub hatch_lod_key: (usize, u64, u32, u32, bool),
    pub wipeout_lod_key: (usize, u64, u32, u32, bool),
    silhouette_key: SilhouetteKey,
    /// This content viewport's non-rectangular clip boundary as a triangle-fan
    /// vertex buffer in the render target's normalized device coords (`None` =
    /// rectangular / unclipped, where the viewport's own render rectangle does
    /// the clipping). Stamped into the stencil once per frame; every content
    /// pass then draws with stencil reference 1 so only the interior survives.
    clip_boundary: Option<(wgpu::Buffer, u32)>,
    /// Ghost copies (25% alpha) of selected wires for the X-ray depth pass.
    gpu_selected_wires: Vec<WireGpu>,
    selected_highlight_gpu_cache: Option<SelectedHighlightGpuCache>,
    /// Reusable GPU overlays for dense entities during changing box previews.
    highlight_wire_cache: rustc_hash::FxHashMap<(u64, [u32; 4]), Vec<WireGpu>>,
    highlight_wire_cache_key: Option<(u64, u64)>,
    highlight_wire_cache_bytes: usize,
    highlight_wire_chunks: rustc_hash::FxHashMap<(u8, [u32; 4]), HighlightWireChunk>,
    highlight_wire_chunk_bytes: usize,
    gpu_selected_circles: Vec<CircleGpu>,
    gpu_selected_ellipses: Vec<EllipseGpu>,
    gpu_selected_block_wires: Vec<BlockWireGpu>,
    /// The edges of the selected and hovered solids, apart from the other
    /// highlighted lines: they go into the mask of the solids' faces.
    solid_edges: HighlightLines,
    /// Command-preview / interim / grip-drag overlay wires. Re-uploaded every
    /// frame they are present (small), drawn on top of the base wire pass — so
    /// a live drag never re-uploads the resident base buffer.
    pub(in crate::scene) gpu_preview_wires: Vec<WireGpu>,
    /// Instanced geometry from INSERT previews must use its block GPU pipeline.
    pub(in crate::scene) gpu_preview_block_wires: Vec<BlockWireGpu>,
    pub(in crate::scene) gpu_preview_circles: Vec<CircleGpu>,
    pub(in crate::scene) gpu_preview_ellipses: Vec<EllipseGpu>,
    /// Halo wires a command or tool points with (`WireModel::is_halo`), in
    /// their own colours, drawn only into the halo mask.
    gpu_halo_wires: Vec<WireGpu>,
    gpu_halo_circles: Vec<CircleGpu>,
    gpu_halo_ellipses: Vec<EllipseGpu>,
    /// The halo wires last uploaded.
    cached_halo_source: Option<std::sync::Arc<Vec<WireModel>>>,
    /// The wires only this view shows on top of the shared base arena (the
    /// objects the annotation scale reaches): drawn in the main wire pass,
    /// in draw order, from these small lists.
    pub(in crate::scene) gpu_overlay_wires: Vec<WireGpu>,
    /// Draw ranges in the same overlay buffers for the pass after text.
    gpu_overlay_late: Vec<WireGpu>,
    /// One upload for the active plan. The exact overlay stays intact.
    pub(in crate::scene) plan_preview: Option<(u64, SharedOverlayGpu)>,
    pub(in crate::scene) drawing_plan: bool,
    pub(in crate::scene) gpu_overlay_block_wires: Vec<BlockWireGpu>,
    pub(in crate::scene) overlay_blocks: wire_gpu::OverlayBlocks,
    pub(in crate::scene) block_view: Option<[f64; 4]>,
    pub(in crate::scene) gpu_overlay_circles: Vec<CircleGpu>,
    pub(in crate::scene) gpu_overlay_ellipses: Vec<EllipseGpu>,
    /// The overlay those lists hold (0 for none).
    pub(in crate::scene) overlay_id: u64,
    /// Whether those lists carry the overlay's blocks, circles and ellipses.
    pub(in crate::scene) overlay_analytical: bool,
    /// The parts of that overlay other slots draw alike, whose buffers those
    /// lists also hold (`MultiPipeline::shared_overlays`).
    pub(in crate::scene) overlay_shared: Vec<std::sync::Arc<SharedOverlayGpu>>,
    /// What the block, circle and ellipse uploads were built from: the arena's
    /// content, or (`analytic_own`) a frozen-layer view's own set, which a
    /// slot borrowing this one's arena must not take.
    pub(in crate::scene) analytic_key: u64,
    pub(in crate::scene) analytic_own: bool,
    /// The overlay's glyphs and block glyphs, drawn with the text pass.
    pub(in crate::scene) overlay_text_gpu: Vec<text_gpu::TextChunkGpu>,
    pub(in crate::scene) overlay_block_text_gpu: Vec<text_gpu::BlockTextGpu>,
    /// Wipeout masks — solid fills rendered after wires in a separate pass via
    /// the legacy per-primitive `WipeoutGpu` renderer.
    /// Shared with the other slots of a sheet that show the same wipeouts.
    gpu_wipeouts: std::sync::Arc<Vec<WipeoutGpu>>,
    /// Per-wipeout draw-time skip flag (Phase 2.3 frustum cull). `true`
    /// when the wipeout's projected AABB sits entirely outside the
    /// viewport rect. Recomputed by `compute_wipeout_lod`.
    wipeout_skip_flags: Vec<bool>,
    gpu_images: Vec<ImageGpu>,
    gpu_live_map: live_map_gpu::LiveMapGpu,
    gpu_point_clouds: point_cloud_gpu::PointCloudGpu,
    /// Batched mesh geometry — every solid's LOD0 concatenated into a few large
    /// buffers so the whole set draws in a handful of calls instead of one per
    /// solid. Hover / selection never re-pack it. Shared with every other slot
    /// drawing the same mesh set (`MultiPipeline::mesh_batch_cache`).
    gpu_mesh_batch: std::sync::Arc<Vec<mesh_gpu::MeshBatchChunk>>,
    /// Small mutable working set rebuilt after entity-only edits. Static chunks
    /// touched by an edit are disabled wholesale and their current handles are
    /// repacked here, keeping the rest of a multi-million-triangle scene resident.
    gpu_mesh_dynamic: Vec<mesh_gpu::MeshBatchChunk>,
    mesh_disabled_chunks: rustc_hash::FxHashSet<usize>,
    mesh_dynamic_handles: rustc_hash::FxHashSet<document::Handle>,
    /// Wire content generation whose geometry the static+dynamic mesh state
    /// mirrors. It gates replay of the same per-entity journal handoff.
    pub cached_mesh_content_id: u64,
    /// Where the uploaded meshes lie in the draw order, and the map those
    /// places came from ([`Pipeline::meshes_moved_in_order`]).
    mesh_orders: rustc_hash::FxHashMap<document::Handle, f32>,
    mesh_order_source: Option<std::sync::Weak<crate::scene::slot_table::DrawDepthMap>>,
    /// Draw ranges for each entity inside the resident mesh chunks. Highlight
    /// overlays reuse these buffers instead of uploading duplicate geometry.
    mesh_ranges_by_handle: rustc_hash::FxHashMap<document::Handle, Vec<MeshResidentRange>>,
    /// Eye-relative view-projection, eye and viewport size of the last
    /// uniform upload: what display LODs are chosen by.
    mesh_lod_view: Option<(glam::Mat4, glam::DVec3, [f32; 2])>,
    /// Each LOD chunk's current level per entry (by active chunk index), kept
    /// across frames for hysteresis.
    mesh_lod_levels: rustc_hash::FxHashMap<usize, Vec<u8>>,
    /// This frame's opaque draws of each LOD chunk: `(level, start, count)`.
    /// A chunk without an entry draws `index_buffer` whole.
    mesh_lod_draws: rustc_hash::FxHashMap<usize, Vec<(u8, u32, u32)>>,
    /// The chunks nothing of which is on the screen.
    mesh_hidden_chunks: rustc_hash::FxHashSet<usize>,
    mesh_highlight_draws: Vec<MeshHighlightDraw>,
    /// The objects whose faces those draws put into the halo mask.
    mesh_highlight_handles: rustc_hash::FxHashSet<document::Handle>,
    /// `(geometry_epoch, selection_generation)` the highlight overlay was built for.
    pub cached_highlight_key: (u64, u64),
    /// `hover_generation` the mesh highlight ranges were last built for. A
    /// rollover / marquee tick rebuilds the (cheap) index ranges without
    /// invalidating the committed-selection draw ranges.
    pub cached_mesh_hover_generation: Option<u64>,
    /// Batched 3DFACE fill (all faces in one buffer) and edges (merged wire).
    gpu_face3d_fill: Option<Face3DGpu>,
    gpu_face3d_edges: Vec<WireGpu>,
    see_through: SeeThrough,
    pub viewcube: ViewCubePipeline,
    /// Strong source guards for category-specific GPU uploads. Holding the old
    /// Arc makes pointer identity ABA-safe: an unchanged category reuses the
    /// same Arc even when an unrelated entity advances `geometry_epoch`.
    pub cached_hatch_source: Option<std::sync::Arc<Vec<HatchModel>>>,
    pub cached_preview_hatch_source: Option<std::sync::Arc<Vec<HatchModel>>>,
    /// The selected fills last uploaded into the halo mask.
    pub cached_selection_hatch_source: Option<std::sync::Arc<Vec<HatchModel>>>,
    pub cached_wipeout_source: Option<std::sync::Arc<Vec<HatchModel>>>,
    /// A pan or zoom can change the visible raster levels without a new source list.
    cached_image_source: Option<(std::sync::Arc<Vec<ImageModel>>, Vec<Option<u32>>)>,
    pub cached_point_cloud_source:
        Option<std::sync::Arc<crate::scene::model::point_cloud::PointCloudSet>>,
    pub cached_text_source: Option<std::sync::Arc<text_set::TextSet>>,
    /// What the block text was uploaded with besides the wires of
    /// `cached_arena_id`: the objects left out (`ArenaBase::hidden_sig`) and
    /// the draw depths (`Scene::draw_depth_generation`).
    pub cached_block_text_key: (u64, u64),
    pub cached_annotation_highlight_source: Option<std::sync::Arc<Vec<WireModel>>>,
    pub cached_selected_annotation_source: Option<std::sync::Arc<Vec<WireModel>>>,
    /// The selected overlay wires of a view over a shared base, by (overlay,
    /// selected annotation) and the selected set: a fresh list each refresh
    /// never matched the selected-highlight cache, so every hover change
    /// re-emitted a SELECT ALL (~200 ms).
    #[allow(clippy::type_complexity)]
    pub cached_selected_extra: Option<(
        (usize, usize),
        std::sync::Arc<rustc_hash::FxHashSet<document::Handle>>,
        std::sync::Arc<Vec<WireModel>>,
    )>,
    pub cached_mesh_source: Option<std::sync::Arc<MeshList>>,
    pub cached_face3d_source: Option<std::sync::Arc<Vec<WireModel>>>,
    pub cached_face3d_depth_source: Option<std::sync::Weak<crate::scene::slot_table::DrawDepthMap>>,
    pub cached_fill_mode: bool,
    /// Last `(geometry_epoch, camera_generation)` value for which GPU buffers
    /// were uploaded. We re-upload when either side changes — pan/zoom bumps
    /// camera_generation, which triggers re-culling and a fresh upload.
    /// `(geometry_epoch, camera_generation, selection_generation)` of the
    /// last static-buffer upload. Selection is tracked so the selected-hatch
    /// tint refreshes on select / deselect (issue #71).
    pub cached_epoch: (u64, u64, u64),
    /// Content id of the wire buffer currently resident on the GPU (Phase
    /// 3.2). When the incoming `ViewportData.wire_content_id` matches, the
    /// world-space wire vertices are unchanged (e.g. a pure pan reused the
    /// Model-tile tessellation) and `upload_wires` is skipped. `u64::MAX` =
    /// nothing uploaded yet.
    pub cached_wire_id: u64,
    /// The content the wire arena was last brought to: the view's own, or
    /// the shared base it draws (`ViewportData::arena_base`).
    pub cached_arena_id: u64,
    /// `(wire_content_id, selection_generation)` the selection xray overlay
    /// (`gpu_selected_wires`) was last built for. Rebuilt when either changes —
    /// a pick bumps only `selection_generation`, refreshing the overlay without
    /// touching the main wire buffers.
    pub cached_selection: (u64, u64),
    /// `hover_generation` the hover half of the xray overlay was last built
    /// for. `None` until the first build. Rollover / marquee ticks bump only
    /// the hover generation, so the committed selection's cached GPU buffers
    /// (sized by the whole selection) are reused untouched.
    pub cached_hover_generation: Option<u64>,
    /// Cached hover-half text highlight uploads — see [`HoverTextGpuCache`].
    hover_text_gpu_cache: Option<HoverTextGpuCache>,
    /// Face upload key; keeps the resident wire Arc uniquely owned by Scene.
    pub cached_face3d_key: (u64, bool, bool, u64),
    /// Whether the wires of this content hold 3-D faces, as those of blocks do.
    faces_among_wires: (u64, bool),
    /// Cached planar-solid visibility for `(wire_content_id, view direction)`.
    pub cached_solid_visibility: (u64, [u32; 3], u64),
    /// Handle → indices into the resident wire set, built once per wire upload
    /// (when `cached_wire_id` changes). Lets the selection/hover xray overlay
    /// gather just the highlighted entity's wires (`O(highlighted)`) instead of
    /// scanning and string-parsing every wire on each hover change. Shared by
    /// `std::sync::Arc` alongside `gpu_wires` — built once per `wire_content_id`
    /// and cloned into every slot that renders it.
    pub wire_handle_index: std::sync::Arc<rustc_hash::FxHashMap<u64, Vec<u32>>>,
    /// Signature of the last frame's rendered scene (camera uniforms, geometry
    /// / selection generations, wire content id, render-mode flags, clip size,
    /// live preview). When the next frame's signature matches, the image is
    /// pixel-identical, so `render` skips every geometry pass + the MSAA
    /// resolve and only re-blits the resolve texture (which still holds it).
    /// This turns a pure cursor move over a large drawing from an O(N)
    /// re-rasterization into a single fullscreen blit. `u64::MAX` = nothing
    /// rendered yet (forces the first frame to render fully).
    pub render_sig: u64,
    /// The fraction of a pixel (`raster.x/y` bits) the resolve texture was
    /// drawn at. Once the view rests, a frame is kept only if it was drawn at
    /// the same fraction as well (`holds_frame`): a pan of the sheet slides a
    /// viewport's frame by whole pixels while the scene navigates.
    pub render_origin: [u32; 2],
    /// Set by `prepare` each frame: `true` when this frame's signature matched
    /// `render_sig`, so `render` may skip the geometry passes. Read (never
    /// written) by `render`, which always runs after `prepare` for the frame.
    pub skip_geometry: bool,
    /// Interaction LOD: set by `prepare` when the view is actively navigating, so
    /// `render` skips the (per-pixel, GPU-dominating) hatch pass this frame. The
    /// scene-render cache holds the full-quality frame once the view settles.
    pub skip_hatch_frame: bool,
    /// Skip the canvas entirely — no clear colour, no background pass — so
    /// whatever was drawn underneath this viewport shows through it.
    pub skip_background: bool,
    /// Draw the points of the clouds and nothing else. The rest of the view
    /// still hides those behind it.
    pub points_alone: bool,
    /// HiddenLine with occluded edges on (VSOCCLUDEDEDGES, or the visual
    /// style's obscured edge flag): solid edges behind faces draw dashed.
    pub occluded_edges: bool,
    /// Stable identity of the viewport that last used this (index-addressed)
    /// pipeline slot. The renderer's viewport list drops off-canvas viewports,
    /// so a slot can be reused by a *different* viewport across frames; when the
    /// occupant changes, all cache keys above belong to the previous one and are
    /// reset so every buffer re-uploads. `u64::MAX` = never used.
    pub slot_id: u64,
    pub(in crate::scene) slot_owner: std::sync::Weak<()>,
}

/// The views and samplers the frame bind group carries beside its uniforms.
struct FrameViews<'a> {
    background: &'a wgpu::TextureView,
    environment: &'a wgpu::TextureView,
    background_sampler: &'a wgpu::Sampler,
    shadow: &'a wgpu::TextureView,
    shadow_sampler: &'a wgpu::Sampler,
    mesh_depth: &'a wgpu::TextureView,
    draw_order: &'a wgpu::Buffer,
}

fn frame_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    views: &FrameViews<'_>,
) -> wgpu::BindGroup {
    let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("viewer.bind_group"),
        layout,
        entries: &[
            entry(0, uniforms.as_entire_binding()),
            entry(1, wgpu::BindingResource::TextureView(views.background)),
            entry(2, wgpu::BindingResource::Sampler(views.background_sampler)),
            entry(3, wgpu::BindingResource::TextureView(views.environment)),
            entry(4, wgpu::BindingResource::Sampler(views.background_sampler)),
            entry(5, wgpu::BindingResource::TextureView(views.shadow)),
            entry(6, wgpu::BindingResource::Sampler(views.shadow_sampler)),
            entry(7, wgpu::BindingResource::TextureView(views.mesh_depth)),
            entry(8, views.draw_order.as_entire_binding()),
        ],
    })
}

mod builder;

/// Whether a selected or hovered wire is drawn highlighted. An unseen pick hull
/// (a point cloud's extents box) or a hidden frame (IMAGEFRAME 0 and its kin)
/// shows then, as it already does inside a block; hidden snap geometry never.
fn shows_highlighted(wire: &WireModel) -> bool {
    wire.display_visible || !wire.snap_only
}

impl Pipeline {
    /// Remember where every reference's analytical instances landed in the
    /// uploads this slot now holds. Without a complete record (or with the
    /// feature off) in-place patching stays disabled until the next full
    /// upload.
    /// GPU copies of this slot's block, circle and ellipse uploads with their
    /// recorded slots pointed at the copies: a slot drawing a content patched
    /// forward from this one's (another viewport scale) patches them in
    /// place instead of rebuilding every block placement (~90 ms).
    pub fn analytic_copy(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<AnalyticCopy> {
        let slots = self.analytic_slots.as_ref()?;
        if slots.blocks_id != std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize
            || slots.circles_id != std::sync::Arc::as_ptr(&self.gpu_circles) as usize
            || slots.ellipses_id != std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize
        {
            return None;
        }
        duplicate_analytic(
            device,
            queue,
            AnalyticSource {
                blocks: &self.gpu_block_wires,
                circles: &self.gpu_circles,
                ellipses: &self.gpu_ellipses,
                by_handle: &slots.by_handle,
                block_buffers: &slots.block_buffers,
                shapes: &slots.shapes,
                depth_generation: slots.depth_generation,
                contributors: &self.partition_contributors,
                partition_depth_generation: self.partition_depth_generation,
            },
        )
    }

    /// A viewport borrowing the arena has no placement map of its own.
    /// Share the owner's geometry and copy just the placements it can hide.
    pub(in crate::scene) fn copy_base_placements(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: u64,
        depth: u64,
    ) -> Option<AnalyticCopy> {
        if self.analytic_own || self.analytic_key != key || self.partition_depth_generation != depth
        {
            return None;
        }
        self.analytic_copy(device, queue)
    }

    /// This slot's analytical uploads and their recorded slots, moved out
    /// whole; the slot is left without any.
    pub fn take_analytic(&mut self) -> Option<AnalyticCopy> {
        let slots = self.analytic_slots.take()?;
        if slots.blocks_id != std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize
            || slots.circles_id != std::sync::Arc::as_ptr(&self.gpu_circles) as usize
            || slots.ellipses_id != std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize
        {
            return None;
        }
        self.analytic_key = u64::MAX;
        self.analytic_own = false;
        Some(AnalyticCopy {
            blocks: std::mem::take(&mut self.gpu_block_wires),
            circles: std::mem::take(&mut self.gpu_circles),
            ellipses: std::mem::take(&mut self.gpu_ellipses),
            by_handle: slots.by_handle,
            block_buffers: slots.block_buffers,
            shapes: slots.shapes,
            depth_generation: slots.depth_generation,
            contributors: std::mem::take(&mut self.partition_contributors),
            partition_depth_generation: self.partition_depth_generation,
        })
    }

    /// Hide `hidden`'s placements in this slot's analytical uploads, written
    /// in place as a patch hides an erased object. The number of references
    /// hidden, or why the uploads could not be written.
    pub fn hide_analytic(
        &self,
        queue: &wgpu::Queue,
        hidden: &rustc_hash::FxHashSet<document::Handle>,
    ) -> Result<usize, &'static str> {
        let slots = self.analytic_slots.as_ref().ok_or("no recorded slots")?;
        let none = analytic_slots::Contribution { blocks: &[], circles: &[], ellipses: &[] };
        let mut edits = Vec::new();
        let mut references = 0;
        for handle in hidden {
            let Some(old) = slots.by_handle.get(handle) else {
                continue;
            };
            match analytic_slots::plan_reference(Some(old), &none, &slots.shapes) {
                analytic_slots::Outcome::Edits(mut more) => {
                    references += 1;
                    edits.append(&mut more);
                }
                analytic_slots::Outcome::Unchanged => {}
                analytic_slots::Outcome::Rebuild(reason) => return Err(reason),
            }
        }
        slots.apply(queue, &edits)?;
        Ok(references)
    }

    /// Take an [`AnalyticCopy`] as this slot's own uploads.
    pub fn install_analytic_copy(&mut self, copy: AnalyticCopy) {
        self.gpu_block_wires = copy.blocks;
        self.gpu_circles = copy.circles;
        self.gpu_ellipses = copy.ellipses;
        self.partition_contributors = copy.contributors;
        self.partition_depth_generation = copy.partition_depth_generation;
        self.analytic_slots = Some(analytic_slots::AnalyticSlots {
            by_handle: copy.by_handle,
            block_buffers: copy.block_buffers,
            shapes: copy.shapes,
            circle_buffer: self.gpu_circles.first().map(|gpu| gpu.instance_buffer.clone()),
            ellipse_buffer: self.gpu_ellipses.first().map(|gpu| gpu.instance_buffer.clone()),
            blocks_id: std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize,
            circles_id: std::sync::Arc::as_ptr(&self.gpu_circles) as usize,
            ellipses_id: std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize,
            depth_generation: copy.depth_generation,
        });
    }

    pub fn record_analytic_slots(
        &mut self,
        blocks: Option<wire_gpu::BlockTracking>,
        circles: Vec<(document::Handle, analytic_slots::CurveSlot)>,
        ellipses: Vec<(document::Handle, analytic_slots::CurveSlot)>,
        depth_generation: u64,
    ) {
        self.analytic_slots = None;
        let Some(blocks) = blocks.filter(|_| analytic_slots::enabled()) else {
            return;
        };
        if self.gpu_circles.len() > 1 || self.gpu_ellipses.len() > 1 {
            return;
        }
        let mut by_handle: rustc_hash::FxHashMap<document::Handle, analytic_slots::HandleSlots> =
            rustc_hash::FxHashMap::default();
        for (handle, slot) in blocks.slots {
            by_handle.entry(handle).or_default().blocks.push(slot);
        }
        for (handle, slot) in circles {
            by_handle.entry(handle).or_default().circles.push(slot);
        }
        for (handle, slot) in ellipses {
            by_handle.entry(handle).or_default().ellipses.push(slot);
        }
        self.analytic_slots = Some(analytic_slots::AnalyticSlots {
            by_handle,
            block_buffers: blocks.buffers,
            shapes: blocks.shapes,
            circle_buffer: self
                .gpu_circles
                .first()
                .map(|gpu| gpu.instance_buffer.clone()),
            ellipse_buffer: self
                .gpu_ellipses
                .first()
                .map(|gpu| gpu.instance_buffer.clone()),
            blocks_id: std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize,
            circles_id: std::sync::Arc::as_ptr(&self.gpu_circles) as usize,
            ellipses_id: std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize,
            depth_generation,
        });
    }

    /// Apply an edit patch to the analytical uploads by overwriting the
    /// changed references' instances. `Err` names why that was not possible,
    /// and nothing was written.
    pub fn patch_analytic_in_place(
        &mut self,
        queue: &wgpu::Queue,
        patch: &crate::scene::WireGpuPatch,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        depth_generation: u64,
    ) -> Result<usize, &'static str> {
        let Some(slots) = self.analytic_slots.as_ref() else {
            return Err("no recorded slots");
        };
        if slots.depth_generation != depth_generation {
            return Err("draw order was relabelled");
        }
        if slots.blocks_id != std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize
            || slots.circles_id != std::sync::Arc::as_ptr(&self.gpu_circles) as usize
            || slots.ellipses_id != std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize
        {
            return Err("uploads were replaced");
        }
        let mut edits = Vec::new();
        for &(handle, _) in patch.changes.iter() {
            let run = patch
                .runs
                .get(&handle)
                .map(|wires| wires.as_slice())
                .unwrap_or(&[]);
            let part = wire_arena::partition_run(run, depth_map);
            let blocks = wire_gpu::new_blocks(&part.instanced, depth_map);
            let contribution = analytic_slots::Contribution {
                blocks: &blocks,
                circles: &part.circle_instances,
                ellipses: &part.ellipse_instances,
            };
            match analytic_slots::plan_reference(
                slots.by_handle.get(&handle),
                &contribution,
                &slots.shapes,
            ) {
                analytic_slots::Outcome::Unchanged => {}
                analytic_slots::Outcome::Edits(mut more) => edits.append(&mut more),
                analytic_slots::Outcome::Rebuild(reason) => return Err(reason),
            }
        }
        slots.apply(queue, &edits)?;
        Ok(edits.len())
    }

    /// Build resident batches and a handle index shared across viewport slots.
    pub fn build_wire_buffers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        block_geometry: &mut wire_gpu::BlockGeometryCache,
    ) -> (
        std::sync::Arc<Vec<WireGpu>>,
        std::sync::Arc<Vec<BlockWireGpu>>,
        std::sync::Arc<rustc_hash::FxHashMap<u64, Vec<u32>>>,
        std::sync::Arc<Vec<CircleGpu>>,
        std::sync::Arc<Vec<EllipseGpu>>,
    ) {
        // Keep the submission order of the ordinary wire pass. Wires for
        // separate passes do not split a run: otherwise alternating blocks
        // and lines create thousands of small buffers and bind groups.
        use wire_arena::WireKind;
        let mut batches = Vec::new();
        let mut block_wires = Vec::new();
        let mut run = Vec::new();
        let mut run_kind = WireKind::Regular;
        let mut flush = |run: &mut Vec<&WireModel>, kind| {
            if !run.is_empty() {
                // Native path over a contiguous run slice (the common case:
                // no block wire interleaved) avoids re-collecting refs;
                // from_run's native path is identical to from_run_refs'
                // modulo the buffer label. Non-contiguous runs and the
                // compat path keep the refs upload.
                let contiguous = run.windows(2).all(|w| {
                    w[1] as *const WireModel as usize - w[0] as *const WireModel as usize
                        == std::mem::size_of::<WireModel>()
                });
                if self.wire_const_bgl.is_some() && contiguous {
                    // SAFETY: `run` holds references to consecutive elements
                    // of `wires` (verified by the contiguity check above:
                    // each successive pointer differs by exactly one
                    // WireModel stride), and `wires` outlives this flush
                    // call, so the run forms a valid &[WireModel] slice.
                    // It is consumed synchronously by from_run and never
                    // stored.
                    let slice: &[WireModel] = unsafe {
                        std::slice::from_raw_parts(run[0], run.len())
                    };
                    batches.extend(WireGpu::from_run(
                        device,
                        queue,
                        slice,
                        depth_map,
                        kind == WireKind::MeshEdge,
                        self.wire_const_bgl.as_ref(),
                    ));
                } else {
                    batches.extend(WireGpu::from_run_refs(
                        device,
                        queue,
                        run,
                        depth_map,
                        kind == WireKind::MeshEdge,
                        self.wire_const_bgl.as_ref(),
                    ));
                }
                run.clear();
            }
        };
        for wire in wires {
            let kind = wire_arena::classify_wire(wire);
            match kind {
                WireKind::Block => wire_gpu::push_block_refs(wire, &mut block_wires),
                WireKind::Regular | WireKind::MeshEdge => {
                    if kind != run_kind {
                        flush(&mut run, run_kind);
                        run_kind = kind;
                    }
                    run.push(wire);
                }
                WireKind::Invisible | WireKind::Circle | WireKind::Ellipse | WireKind::Empty => {}
            }
        }
        flush(&mut run, run_kind);
        let block_batches = BlockWireGpu::from_wires(
            device,
            queue,
            &block_wires,
            depth_map,
            None,
            wire_gpu::BlockWireTarget {
                const_bgl: &self.block_wire_const_bgl,
                mode: self.block_wire_mode,
            },
            Some(block_geometry),
        );

        let index = wire_arena::build_handle_index(wires);
        let circle_batches = self.upload_circles(device, queue, wires, depth_map);
        let ellipse_batches = self.upload_ellipses(device, queue, wires, depth_map);
        (
            std::sync::Arc::new(batches),
            std::sync::Arc::new(block_batches),
            index,
            std::sync::Arc::new(circle_batches),
            std::sync::Arc::new(ellipse_batches),
        )
    }

    /// Build the selection xray overlay: full-brightness copies of the wires
    /// whose entity handle is in `highlight`, drawn on top so the selection is
    /// always visible. Selection is no longer baked into the wire tessellation,
    /// so this is driven by the live highlight set and rebuilt only when the
    /// selection (or the underlying wire content) changes — picking an entity
    /// refreshes just this overlay instead of re-tessellating the model. The
    /// xray pass applies neither scissor nor mesh-edge skip, so everything
    /// merges into one order-preserving run.
    /// Split highlighted wires into analytic instances and the wires that need
    /// real geometry, in one extraction pass per wire.
    #[allow(clippy::type_complexity)]
    fn classify_highlight_wires<'a>(
        wires: &[&'a WireModel],
        color: Option<[f32; 4]>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> (
        Vec<CircleInstance>,
        Vec<EllipseInstance>,
        Vec<&'a WireModel>,
        Vec<wire_gpu::BlockRef<'a>>,
    ) {
        use crate::par::prelude::*;
        // Pure per-wire work, so it fans out; `collect` on an indexed
        // parallel iterator keeps the order, and the order is what decides
        // the instance layout.
        let per: Vec<(
            Option<Vec<CircleInstance>>,
            Option<Vec<EllipseInstance>>,
            bool,
        )> = wires
            .par_iter()
            .map(|&wire| {
                if wire.render_instance.is_some() || wire.stub().is_some() {
                    return (None, None, true);
                }
                let depth = wire_gpu::wire_draw_depth(wire, depth_map);
                let mut circles = circle_gpu::extract_circle_instances(wire, depth);
                let mut ellipses = if circles.is_none() {
                    ellipse_gpu::extract_ellipse_instances(wire, depth)
                } else {
                    None
                };
                if let Some(color) = color {
                    if let Some(instances) = circles.as_mut() {
                        for instance in instances {
                            instance.color = color;
                            instance.extra[0] = 0.0;
                        }
                    }
                    if let Some(instances) = ellipses.as_mut() {
                        for instance in instances {
                            instance.color = color;
                            instance.params[3] = 0.0;
                        }
                    }
                }
                (circles, ellipses, false)
            })
            .collect();

        // The per-wire classification is already materialized, so the output
        // sizes are known exactly: pre-size instead of growing (realloc
        // copies of 128-144 B instances dominated this on SELECT ALL).
        // `blocks` may still grow: one wire can emit several block refs.
        let (circle_total, ellipse_total, regular_total, block_total) =
            per.iter().fold((0usize, 0usize, 0usize, 0usize), |(c, e, r, b), (wc, we, is_block)| {
                (
                    c + wc.as_ref().map_or(0, Vec::len),
                    e + we.as_ref().map_or(0, Vec::len),
                    r + usize::from(!*is_block && wc.is_none() && we.is_none()),
                    b + usize::from(*is_block),
                )
            });
        let mut circles: Vec<CircleInstance> = Vec::with_capacity(circle_total);
        let mut ellipses: Vec<EllipseInstance> = Vec::with_capacity(ellipse_total);
        let mut regular: Vec<&'a WireModel> = Vec::with_capacity(regular_total);
        let mut blocks: Vec<wire_gpu::BlockRef<'a>> = Vec::with_capacity(block_total);
        for (&wire, (wire_circles, wire_ellipses, is_block)) in wires.iter().zip(per) {
            if is_block {
                wire_gpu::push_block_refs(wire, &mut blocks);
                let circle_start = circles.len();
                let ellipse_start = ellipses.len();
                wire_gpu::push_stub_analytical_instances(wire, depth_map, &mut circles, &mut ellipses);
                if let Some(color) = color {
                    for instance in &mut circles[circle_start..] {
                        instance.color = color;
                        instance.extra[0] = 0.0;
                    }
                    for instance in &mut ellipses[ellipse_start..] {
                        instance.color = color;
                        instance.params[3] = 0.0;
                    }
                }
                continue;
            }
            let shaped = wire_circles.is_some() || wire_ellipses.is_some();
            if let Some(instances) = wire_circles {
                circles.extend(instances);
            }
            if let Some(instances) = wire_ellipses {
                ellipses.extend(instances);
            }
            if !shaped {
                regular.push(wire);
            }
        }
        (circles, ellipses, regular, blocks)
    }

    pub fn prepare_highlight_wire_cache(&mut self, wire_id: u64, depth_generation: u64) {
        let key = (wire_id, depth_generation);
        if self.highlight_wire_cache_key != Some(key) {
            self.highlight_wire_cache.clear();
            self.highlight_wire_cache_bytes = 0;
            self.highlight_wire_chunks.clear();
            self.highlight_wire_chunk_bytes = 0;
            self.highlight_wire_cache_key = Some(key);
        }
    }

    /// Keep the unchanged portions of a large regular-wire highlight on the
    /// GPU while a selection marquee changes. Buckets are stable for a handle
    /// and cached only while wire geometry and draw depths are unchanged.
    fn highlight_small_wire_chunks(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        color: [f32; 4],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        transient: &rustc_hash::FxHashSet<usize>,
    ) -> Vec<WireGpu> {
        const BUCKETS: usize = 32;
        const MIN_WIRES: usize = 512;
        const MAX_BYTES: usize = 32 * 1024 * 1024;
        if wires.len() < MIN_WIRES {
            return WireGpu::from_highlight_refs(
                device, queue, wires, color, depth_map, self.wire_const_bgl.as_ref(),
            );
        }
        let mut buckets: [Vec<&WireModel>; BUCKETS] = std::array::from_fn(|_| Vec::new());
        let mut uncached = Vec::new();
        for &wire in wires {
            let ptr = wire as *const WireModel as usize;
            if transient.contains(&ptr) {
                uncached.push(wire);
            } else if let Some(handle) = wire_gpu::fast_parse_u64(&wire.name) {
                buckets[((handle >> 8) as usize) % BUCKETS].push(wire);
            } else {
                uncached.push(wire);
            }
        }
        let mut output = WireGpu::from_highlight_refs(
            device, queue, &uncached, color, depth_map, self.wire_const_bgl.as_ref(),
        );
        let mut reused = 0;
        let mut rebuilt = 0;
        for (bucket, group) in buckets.iter().enumerate() {
            if group.is_empty() {
                continue;
            }
            let mut members: Vec<usize> = group
                .iter()
                .map(|wire| *wire as *const WireModel as usize)
                .collect();
            members.sort_unstable();
            let key = (bucket as u8, color.map(f32::to_bits));
            if let Some(cached) = self.highlight_wire_chunks.get(&key) {
                if cached.members == members {
                    output.extend(cached.gpu.iter().cloned());
                    reused += 1;
                    continue;
                }
            }
            if let Some(old) = self.highlight_wire_chunks.remove(&key) {
                self.highlight_wire_chunk_bytes = self.highlight_wire_chunk_bytes.saturating_sub(old.bytes);
            }
            let gpu = WireGpu::from_highlight_refs(
                device, queue, group, color, depth_map, self.wire_const_bgl.as_ref(),
            );
            let bytes = gpu
                .iter()
                .fold(0usize, |sum, wire| {
                    sum.saturating_add(
                        usize::try_from(wire.instance_buffer.size()).unwrap_or(usize::MAX),
                    )
                })
                .saturating_add(
                    group
                        .len()
                        .saturating_mul(std::mem::size_of::<wire_gpu::WireConst>()),
                );
            if bytes <= MAX_BYTES.saturating_sub(self.highlight_wire_chunk_bytes) {
                self.highlight_wire_chunk_bytes += bytes;
                self.highlight_wire_chunks.insert(
                    key,
                    HighlightWireChunk {
                        members,
                        gpu: gpu.clone(),
                        bytes,
                    },
                );
            }
            output.extend(gpu);
            rebuilt += 1;
        }
        if crate::perf::enabled() {
            crate::perf_record!("[perf] highlight-chunks reused={reused} rebuilt={rebuilt}");
        }
        output
    }

    fn highlight_regular_wires(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        color: [f32; 4],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        annotation_context_wires: &[WireModel],
        lent: Option<LentArena<'_>>,
    ) -> Vec<WireGpu> {
        const MIN_POINTS: usize = 8192;
        const MAX_CACHE_BYTES: usize = 128 * 1024 * 1024;
        if self.highlight_wire_cache_key.is_none() {
            return WireGpu::from_highlight_refs(
                device,
                queue,
                wires,
                color,
                depth_map,
                self.wire_const_bgl.as_ref(),
            );
        }

        let phase = crate::perf::enabled().then(iced::time::Instant::now);
        // Annotation outlines are transient and can share an entity handle
        // with resident wires. Never include them in a resident cache entry.
        let transient: rustc_hash::FxHashSet<usize> = annotation_context_wires
            .iter().map(|wire| wire as *const WireModel as usize).collect();
        // Each wire's handle (None: transient or unnamed) and whether it is a
        // plain run, parsed once and in parallel (SELECT ALL: 100k wires).
        let parsed: Vec<Option<(u64, bool)>> = {
            use crate::par::prelude::*;
            wires
                .par_iter()
                .map(|wire| {
                    if transient.contains(&(*wire as *const WireModel as usize)) {
                        return None;
                    }
                    wire_gpu::fast_parse_u64(&wire.name).map(|handle| {
                        (handle, wire_arena::classify_wire(wire) == wire_arena::WireKind::Regular)
                    })
                })
                .collect()
        };
        // One map keyed by the parsed handle: (total points, wire count,
        // ever-ineligible). `counts` and `wire_counts` previously duplicated
        // the key set with two entries + a set insert per wire.
        let mut counts = rustc_hash::FxHashMap::<u64, (usize, usize, bool)>::default();
        for (wire, parsed) in wires.iter().zip(&parsed) {
            if let Some((handle, regular)) = *parsed {
                let entry = counts.entry(handle).or_default();
                entry.0 += wire.points.len();
                entry.1 += 1;
                entry.2 |= !regular;
            }
        }
        // A large selection (SELECT ALL, a layer's worth) tints every regular
        // object from the resident arena: re-emitting their instances on the
        // CPU took 150 ms for 95k objects. Adjacent objects merge into a few
        // draw ranges. A small selection keeps the per-object threshold.
        const LARGE_SELECTION: usize = 2048;
        let dense_min_points = if counts.len() > LARGE_SELECTION { 0 } else { MIN_POINTS };
        let wire_counts: rustc_hash::FxHashMap<document::Handle, usize> = counts
            .iter()
            .filter(|(_, (points, _, ineligible))| !ineligible && *points >= dense_min_points)
            .map(|(&handle, (_, wire_count, _))| (document::Handle::new(handle), *wire_count))
            .collect();
        let t_count = phase.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        // A slot drawing another slot's arena tints through that arena.
        let source = match (&self.wire_arena, lent) {
            (Some(arena), _) => Some((arena, self.wire_arena_id, self.wire_arena_depth_generation)),
            (None, Some(lent)) => Some((lent.arena, lent.content_id, lent.depth_generation)),
            (None, None) => None,
        };
        let (mut output, reused) = match (source, &self.wire_const_bgl, self.highlight_wire_cache_key) {
            (Some((arena, arena_id, arena_depth)), Some(bgl), Some((wire_id, depth_generation)))
                if arena_id == wire_id && arena_depth == depth_generation =>
            {
                arena.highlight_dense(
                    device,
                    queue,
                    bgl,
                    &wire_counts,
                    color,
                    &mut self.dense_highlight_consts,
                )
            }
            _ => (Vec::new(), rustc_hash::FxHashSet::default()),
        };
        let t_dense = phase.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let mut groups = rustc_hash::FxHashMap::<u64, Vec<&WireModel>>::default();
        let mut small = Vec::new();
        for (&wire, parsed) in wires.iter().zip(&parsed) {
            if transient.contains(&(wire as *const WireModel as usize)) {
                small.push(wire);
                continue;
            }
            match parsed.map(|(handle, _)| handle) {
                Some(handle) if reused.contains(&document::Handle::new(handle)) => {}
                Some(handle) if counts.get(&handle).map_or(0, |(points, _, _)| *points) >= MIN_POINTS => {
                    groups.entry(handle).or_default().push(wire);
                }
                _ => small.push(wire),
            }
        }
        let t_split = phase.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        output.extend(
            self.highlight_small_wire_chunks(device, queue, &small, color, depth_map, &transient),
        );
        if let Some(started) = phase.filter(|_| wires.len() > 4096) {
            crate::perf_record!(
                "[perf] highlight-regular-detail count={:.1} dense={:.1} split={:.1} small={:.1} wires={} dense_handles={} reused={} small_wires={}",
                t_count.unwrap_or(0.0),
                t_dense.unwrap_or(0.0) - t_count.unwrap_or(0.0),
                t_split.unwrap_or(0.0) - t_dense.unwrap_or(0.0),
                started.elapsed().as_secs_f64() * 1000.0 - t_split.unwrap_or(0.0),
                wires.len(),
                wire_counts.len(),
                reused.len(),
                small.len(),
            );
        }
        for (handle, group) in groups {
            let key = (handle, color.map(f32::to_bits));
            if let Some(cached) = self.highlight_wire_cache.get(&key) {
                output.extend(cached.iter().cloned());
                continue;
            }
            let gpu = WireGpu::from_highlight_refs(
                device, queue, &group, color, depth_map, self.wire_const_bgl.as_ref(),
            );
            let bytes = gpu
                .iter()
                .fold(0usize, |total, wire| {
                    total.saturating_add(
                        usize::try_from(wire.instance_buffer.size()).unwrap_or(usize::MAX),
                    )
                })
                .saturating_add(
                    group
                        .len()
                        .saturating_mul(std::mem::size_of::<wire_gpu::WireConst>()),
                );
            if bytes <= MAX_CACHE_BYTES.saturating_sub(self.highlight_wire_cache_bytes) {
                self.highlight_wire_cache_bytes += bytes;
                self.highlight_wire_cache.insert(key, gpu.clone());
            }
            output.extend(gpu);
        }
        output
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload_split_highlights(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        selected_annotation: &std::sync::Arc<Vec<WireModel>>,
        hover_annotation: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        selected_tint: Option<[f32; 4]>,
        wire_id: u64,
        depth_generation: u64,
        refresh_selected: bool,
        refresh_hover: bool,
        hover_key: (u64, u64),
        lent: Option<LentArena<'_>>,
    ) {
        let tint_key = selected_tint.map(|color| color.map(f32::to_bits));
        let selected_cache_ready = self.selected_highlight_gpu_cache.as_ref().is_some_and(|cache| {
            cache.wire_id == wire_id
                && cache.depth_generation == depth_generation
                && cache.tint == tint_key
                && cache.selected == *selected
                && (std::sync::Arc::ptr_eq(&cache.annotation, selected_annotation)
                    || (cache.annotation.is_empty() && selected_annotation.is_empty()))
        });
        let empty = rustc_hash::FxHashSet::default();
        // The committed-selection half only re-emits when the caller says the
        // selection (or the wires under it) changed. Hover-only bumps — every
        // rollover and marquee tick — skip the O(selected) gather, re-emit and
        // re-upload entirely, reusing the cached GPU buffers untouched.
        // The cache key holds every input of the half (content, depths, tint,
        // the set itself, its annotation wires): a generation bump with the
        // same set (a SELECT ending, a pickfirst commit) re-emitted a SELECT
        // ALL for nothing (~170 ms).
        let _ = refresh_selected;
        if !selected_cache_ready {
            self.upload_selected_wires(
                device,
                queue,
                wires,
                selected,
                &empty,
                selected_annotation,
                depth_map,
                selected_tint,
                lent,
            );
            self.upload_text_highlight(
                device,
                queue,
                wires,
                selected,
                &empty,
                selected_annotation,
                depth_map,
                selected_tint,
            );
            self.selected_highlight_gpu_cache = Some(SelectedHighlightGpuCache {
                wire_id,
                depth_generation,
                tint: tint_key,
                selected: selected.clone(),
                annotation: std::sync::Arc::clone(selected_annotation),
                wires: self.gpu_selected_wires.clone(),
                blocks: self.gpu_selected_block_wires.clone(),
                solid_edges: self.solid_edges.clone(),
                circles: self.gpu_selected_circles.clone(),
                ellipses: self.gpu_selected_ellipses.clone(),
                text: self.text_highlight_gpu.clone(),
                block_text: self.block_text_highlight_gpu.clone(),
            });
        }
        // The hover half re-emits only when it changed. The hover set is
        // `hovered − selected`, so a selection change also changes it. The
        // text uploads are additionally cached on the render-side hover key:
        // a marquee over text-heavy content re-emits the wire instances (the
        // small-chunk cache covers those) but must not re-copy every hovered
        // glyph vertex per tick.
        if refresh_hover {
            // No hover_only set: the inner uploads filter hovered by the
            // real selected set themselves (as the combined path does).
            self.upload_selected_wires_inner(
                device,
                queue,
                wires,
                &empty,
                hovered,
                selected,
                hover_annotation,
                depth_map,
                selected_tint,
                lent,
            );
            if self
                .hover_text_gpu_cache
                .as_ref()
                .is_some_and(|cache| cache.key == hover_key)
            {
                let cache = self.hover_text_gpu_cache.as_ref().unwrap();
                self.text_highlight_gpu = cache.text.clone();
                self.block_text_highlight_gpu = cache.block_text.clone();
            } else {
                self.upload_text_highlight_inner(
                    device,
                    queue,
                    wires,
                    &empty,
                    hovered,
                    selected,
                    hover_annotation,
                    depth_map,
                    selected_tint,
                );
                self.hover_text_gpu_cache = Some(HoverTextGpuCache {
                    key: hover_key,
                    text: self.text_highlight_gpu.clone(),
                    block_text: self.block_text_highlight_gpu.clone(),
                });
            }
            // Draw committed selection before the current hover, as in the
            // combined overlay.
            let cache = self.selected_highlight_gpu_cache.as_ref();
            fn prepend<T: Clone>(cached: &[T], live: &mut Vec<T>) {
                live.splice(0..0, cached.iter().cloned());
            }
            if let Some(cache) = cache {
                prepend(&cache.wires, &mut self.gpu_selected_wires);
                prepend(&cache.blocks, &mut self.gpu_selected_block_wires);
                prepend(&cache.solid_edges.wires, &mut self.solid_edges.wires);
                prepend(&cache.solid_edges.blocks, &mut self.solid_edges.blocks);
                prepend(&cache.solid_edges.circles, &mut self.solid_edges.circles);
                prepend(&cache.solid_edges.ellipses, &mut self.solid_edges.ellipses);
                prepend(&cache.circles, &mut self.gpu_selected_circles);
                prepend(&cache.ellipses, &mut self.gpu_selected_ellipses);
                prepend(&cache.text, &mut self.text_highlight_gpu);
                prepend(&cache.block_text, &mut self.block_text_highlight_gpu);
            }
        }
    }

    pub fn upload_selected_wires(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        annotation_context_wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        selected_tint: Option<[f32; 4]>,
        lent: Option<LentArena<'_>>,
    ) {
        self.upload_selected_wires_inner(
            device,
            queue,
            wires,
            selected,
            hovered,
            selected,
            annotation_context_wires,
            depth_map,
            selected_tint,
            lent,
        )
    }

    /// `upload_selected_wires` with the hover-exclusion set explicit, so the
    /// hover-only refresh can pass the real selection as the exclusion set
    /// instead of materializing `hovered − selected` first.
    #[allow(clippy::too_many_arguments)]
    fn upload_selected_wires_inner(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        hover_exclude: &rustc_hash::FxHashSet<document::Handle>,
        annotation_context_wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        selected_tint: Option<[f32; 4]>,
        lent: Option<LentArena<'_>>,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        if selected.is_empty() && hovered.is_empty() && annotation_context_wires.is_empty() {
            self.gpu_selected_wires = vec![];
            self.gpu_selected_block_wires = vec![];
            self.solid_edges = HighlightLines::default();
            self.gpu_selected_circles = vec![];
            self.gpu_selected_ellipses = vec![];
            return;
        }
        // Gather borrowed highlighted wires via the prebuilt index —
        // O(highlighted), no per-wire string parse or deep geometry clone.
        let mut selected_wires: Vec<&WireModel> = Vec::new();
        let mut hover_wires: Vec<&WireModel> = Vec::new();
        // The lines of an object whose faces go into the mask of the solids.
        let mut selected_solids: Vec<&WireModel> = Vec::new();
        let mut hover_solids: Vec<&WireModel> = Vec::new();
        for h in selected {
            let into = if self.mesh_highlight_handles.contains(h) {
                &mut selected_solids
            } else {
                &mut selected_wires
            };
            if let Some(idxs) = self.wire_handle_index.get(&h.value()) {
                debug_assert!(
                    idxs.windows(2).all(|pair| pair[0] <= pair[1]),
                    "wire_handle_index slots must stay ascending",
                );
                for &i in idxs {
                    if let Some(w) = wires.get(i as usize) {
                        if !shows_highlighted(w) {
                            continue;
                        }
                        into.push(w);
                    }
                }
            }
        }
        for h in hovered.iter().filter(|handle| !hover_exclude.contains(handle)) {
            let into = if self.mesh_highlight_handles.contains(h) {
                &mut hover_solids
            } else {
                &mut hover_wires
            };
            if let Some(idxs) = self.wire_handle_index.get(&h.value()) {
                for &i in idxs {
                    if let Some(w) = wires.get(i as usize) {
                        if !shows_highlighted(w) {
                            continue;
                        }
                        into.push(w);
                    }
                }
            }
        }
        for wire in annotation_context_wires {
            if !wire.display_visible {
                continue;
            }
            let solid = !self.mesh_highlight_handles.is_empty()
                && crate::scene::Scene::handle_from_wire_name(
                    wire.name.strip_prefix(MESH_EDGE_PREFIX).unwrap_or(&wire.name),
                )
                .is_some_and(|handle| self.mesh_highlight_handles.contains(&handle));
            match (solid, wire.selected) {
                (true, true) => selected_solids.push(wire),
                (true, false) => hover_solids.push(wire),
                (false, true) => selected_wires.push(wire),
                (false, false) => hover_wires.push(wire),
            }
        }
        let t_gather = perf_started.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let mut upload = |selected: &[&WireModel], hovered: &[&WireModel]| {
            self.upload_highlight_lines(
                device,
                queue,
                (selected, selected_tint),
                hovered,
                annotation_context_wires,
                depth_map,
                lent,
            )
        };
        let lines = upload(&selected_wires, &hover_wires);
        let solid_edges = upload(&selected_solids, &hover_solids);
        self.gpu_selected_wires = lines.wires;
        self.gpu_selected_block_wires = lines.blocks;
        self.gpu_selected_circles = lines.circles;
        self.gpu_selected_ellipses = lines.ellipses;
        self.solid_edges = solid_edges;
        if let Some(started) = perf_started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms >= 1.0 {
                let gather = t_gather.unwrap_or(0.0);
                crate::perf_record!(
                    "[perf] wire-highlight-detail gather={gather:.1} upload={:.1}",
                    elapsed_ms - gather,
                );
                crate::perf_record!(
                    "[perf] wire-highlight {:>7.1}ms handles={} wires={}",
                    elapsed_ms,
                    selected.len()
                        + hovered
                            .iter()
                            .filter(|handle| !selected.contains(handle))
                            .count(),
                    selected_wires.len()
                        + hover_wires.len()
                        + selected_solids.len()
                        + hover_solids.len(),
                );
            }
        }
    }

    /// One set of highlighted lines, the selected ones in `tint` (`None`
    /// with the selection effect off: they show no highlight then) and the
    /// hovered ones in the hover colour.
    #[allow(clippy::too_many_arguments)]
    fn upload_highlight_lines(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (selected, tint): (&[&WireModel], Option<[f32; 4]>),
        hovered: &[&WireModel],
        annotation_context_wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        lent: Option<LentArena<'_>>,
    ) -> HighlightLines {
        let mut out = HighlightLines::default();
        let (mut circles, mut ellipses) = (Vec::new(), Vec::new());
        for (wires, tint) in [(selected, tint), (hovered, Some(WireModel::hover()))] {
            let Some(color) = tint.filter(|_| !wires.is_empty()) else {
                continue;
            };
            let (round, oval, regular, blocks) =
                Self::classify_highlight_wires(wires, tint, depth_map);
            circles.extend(round);
            ellipses.extend(oval);
            out.wires.extend(self.highlight_regular_wires(
                device,
                queue,
                &regular,
                color,
                depth_map,
                annotation_context_wires,
                lent,
            ));
            out.blocks.extend(BlockWireGpu::from_wires(
                device,
                queue,
                &blocks,
                depth_map,
                tint,
                wire_gpu::BlockWireTarget {
                    const_bgl: &self.block_wire_const_bgl,
                    mode: self.block_wire_mode,
                },
                None,
            ));
        }
        if !circles.is_empty() {
            let label = "viewer.selected_circles";
            out.circles.push(CircleGpu::from_instances(device, queue, label, &circles));
        }
        if !ellipses.is_empty() {
            let label = "viewer.selected_ellipses";
            out.ellipses.push(EllipseGpu::from_instances(device, queue, label, &ellipses));
        }
        out
    }

    /// Build the text-highlight overlay: the glyph quads of just the selected /
    /// hovered text, recoloured (selection blue, hover orange) and drawn over
    /// the base text pass. Uses the same handle→wire index as the selected-wire
    /// overlay, so it is O(highlighted). Empty when nothing is highlighted.
    pub fn upload_text_highlight(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        annotation_context_wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        selected_tint: Option<[f32; 4]>,
    ) {
        self.upload_text_highlight_inner(
            device,
            queue,
            wires,
            selected,
            hovered,
            selected,
            annotation_context_wires,
            depth_map,
            selected_tint,
        )
    }

    /// `upload_text_highlight` with the hover-exclusion set explicit (see
    /// `upload_selected_wires_inner`).
    #[allow(clippy::too_many_arguments)]
    fn upload_text_highlight_inner(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        hover_exclude: &rustc_hash::FxHashSet<document::Handle>,
        annotation_context_wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        selected_tint: Option<[f32; 4]>,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        if selected.is_empty() && hovered.is_empty() && annotation_context_wires.is_empty() {
            self.text_highlight_gpu.clear();
            self.block_text_highlight_gpu.clear();
            return;
        }
        let mut out: Vec<text_gpu::TextVertex> = Vec::new();
        let mut selected_blocks: Vec<&WireModel> = Vec::new();
        let mut hover_blocks: Vec<&WireModel> = Vec::new();
        // The glyphs at the depth the text pass draws them at: it adds the
        // wire's draw order (`gather_text_verts`). Without it the highlight
        // lay behind its own text and the depth test hid it (#4973).
        fn push_text(
            w: &WireModel,
            tint: [f32; 4],
            depth_map: &crate::scene::slot_table::DrawDepthMap,
            out: &mut Vec<text_gpu::TextVertex>,
        ) {
            let d = wire_gpu::wire_draw_depth(w, depth_map);
            for v in &w.text_verts {
                out.push(text_gpu::TextVertex {
                    color: [tint[0], tint[1], tint[2], v.color[3]],
                    draw_depth: v.draw_depth + d,
                    ..*v
                });
            }
        }
        fn push<'a>(
            index: &rustc_hash::FxHashMap<u64, Vec<u32>>,
            handle_val: u64,
            tint: [f32; 4],
            wires: &'a [WireModel],
            depth_map: &crate::scene::slot_table::DrawDepthMap,
            out: &mut Vec<text_gpu::TextVertex>,
            blocks: &mut Vec<&'a WireModel>,
        ) {
            if let Some(idxs) = index.get(&handle_val) {
                for &i in idxs {
                    if let Some(w) = wires.get(i as usize) {
                        if w.render_instance.is_some() || w.stub().is_some() {
                            blocks.push(w);
                            continue;
                        }
                        push_text(w, tint, depth_map, out);
                    }
                }
            }
        }
        if let Some(tint) = selected_tint {
            // A large selection walks in parallel chunks: SELECT ALL copied
            // ~300k glyph vertices on one thread (60-80 ms).
            use crate::par::prelude::*;
            let handles: Vec<u64> = selected.iter().map(|handle| handle.value()).collect();
            let index = &self.wire_handle_index;
            let parts: Vec<(Vec<text_gpu::TextVertex>, Vec<&WireModel>)> = handles
                .par_chunks(4096)
                .map(|chunk| {
                    let (mut verts, mut blocks) = (Vec::new(), Vec::new());
                    for &handle in chunk {
                        push(index, handle, tint, wires, depth_map, &mut verts, &mut blocks);
                    }
                    (verts, blocks)
                })
                .collect();
            out.reserve(parts.iter().map(|(verts, _)| verts.len()).sum());
            for (verts, blocks) in parts {
                out.extend(verts);
                selected_blocks.extend(blocks);
            }
        }
        for h in hovered.iter().filter(|handle| !hover_exclude.contains(handle)) {
            push(
                &self.wire_handle_index,
                h.value(),
                WireModel::hover(),
                wires,
                depth_map,
                &mut out,
                &mut hover_blocks,
            );
        }
        for wire in annotation_context_wires {
            let tint = if wire.selected {
                selected_tint.unwrap_or(WireModel::SELECTED)
            } else {
                WireModel::hover()
            };
            if !wire.selected || selected_tint.is_some() {
                push_text(wire, tint, depth_map, &mut out);
            }
        }
        let t_gather = perf_started.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        self.text_highlight_gpu = text_gpu::upload_vertices(device, queue, &out);
        let t_upload = perf_started.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let mut block_gpu = if let Some(tint) = selected_tint {
            text_gpu::upload_block_vertex_refs(
                device,
                queue,
                &selected_blocks,
                depth_map,
                Some(tint),
            )
        } else {
            Vec::new()
        };
        block_gpu.extend(text_gpu::upload_block_vertex_refs(
            device,
            queue,
            &hover_blocks,
            depth_map,
            Some(WireModel::hover()),
        ));
        self.block_text_highlight_gpu = block_gpu;
        if let Some(started) = perf_started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms >= 1.0 {
                crate::perf_record!(
                    "[perf] text-highlight {:>7.1}ms vertices={} gather={:.1} upload={:.1} blocks={} ",
                    elapsed_ms,
                    out.len(),
                    t_gather.unwrap_or(0.0),
                    t_upload.unwrap_or(0.0) - t_gather.unwrap_or(0.0),
                    selected_blocks.len() + hover_blocks.len(),
                );
            }
        }
    }

    /// Upload the live overlay (command preview / interim / grip-drag) wires.
    /// Small and refreshed each frame they're present; kept separate from the
    /// base wire buffer so a drag never re-uploads the resident base set.
    /// Upload a view's overlay (see `gpu_overlay_wires`) as the preview
    /// lists are: a few hundred wires, partitioned the same way.
    pub fn upload_overlay_wires(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        upload_analytical: bool,
    ) {
        let preview = (
            std::mem::take(&mut self.gpu_preview_wires),
            std::mem::take(&mut self.gpu_preview_block_wires),
            std::mem::take(&mut self.gpu_preview_circles),
            std::mem::take(&mut self.gpu_preview_ellipses),
        );
        let mut late = Vec::new();
        self.upload_preview_wire_parts(device, queue, wires, depth_map, upload_analytical, Some(&mut late));
        self.gpu_overlay_late = late;
        self.gpu_overlay_wires = std::mem::replace(&mut self.gpu_preview_wires, preview.0);
        self.gpu_overlay_block_wires = std::mem::replace(&mut self.gpu_preview_block_wires, preview.1);
        self.gpu_overlay_circles = std::mem::replace(&mut self.gpu_preview_circles, preview.2);
        self.gpu_overlay_ellipses = std::mem::replace(&mut self.gpu_preview_ellipses, preview.3);
    }

    /// Upload a part of an overlay that other views draw alike, on its own
    /// buffers, for [`Self::attach_shared_overlay`].
    pub fn upload_shared_overlay(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        upload_analytical: bool,
    ) -> SharedOverlayGpu {
        let preview = (
            std::mem::take(&mut self.gpu_preview_wires),
            std::mem::take(&mut self.gpu_preview_block_wires),
            std::mem::take(&mut self.gpu_preview_circles),
            std::mem::take(&mut self.gpu_preview_ellipses),
        );
        let mut late = Vec::new();
        self.upload_preview_wire_parts(device, queue, wires, depth_map, upload_analytical, Some(&mut late));
        SharedOverlayGpu {
            late,
            wires: std::mem::replace(&mut self.gpu_preview_wires, preview.0),
            block_wires: std::mem::replace(&mut self.gpu_preview_block_wires, preview.1),
            circles: std::mem::replace(&mut self.gpu_preview_circles, preview.2),
            ellipses: std::mem::replace(&mut self.gpu_preview_ellipses, preview.3),
            block_text: if wires.is_empty() {
                Vec::new()
            } else {
                text_gpu::upload_block_vertices(device, queue, wires, depth_map)
            },
        }
    }

    /// Draw a shared overlay part beside this view's own overlay, after
    /// [`Self::upload_overlay_wires`] and [`Self::upload_overlay_text`].
    pub fn attach_shared_overlay(&mut self, part: std::sync::Arc<SharedOverlayGpu>) {
        self.gpu_overlay_wires.extend(part.wires.iter().cloned());
        self.gpu_overlay_late.extend(part.late.iter().cloned());
        self.gpu_overlay_block_wires.extend(part.block_wires.iter().cloned());
        self.gpu_overlay_circles.extend(part.circles.iter().cloned());
        self.gpu_overlay_ellipses.extend(part.ellipses.iter().cloned());
        self.overlay_block_text_gpu.extend(part.block_text.iter().cloned());
        self.overlay_shared.push(part);
    }

    /// Upload a view's overlay glyphs (see `gpu_overlay_wires`).
    pub fn upload_overlay_text(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        text: &text_set::TextSet,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) {
        self.overlay_text_gpu = text_gpu::upload_set(device, queue, text, &self.overlay_text_gpu);
        self.overlay_block_text_gpu = if wires.is_empty() {
            Vec::new()
        } else {
            text_gpu::upload_block_vertices(device, queue, wires, depth_map)
        };
    }

    pub fn upload_preview_wires(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) {
        self.upload_preview_wire_parts(device, queue, wires, depth_map, true, None);
    }

    fn upload_preview_wire_parts(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        upload_analytical: bool,
        late: Option<&mut Vec<WireGpu>>,
    ) {
        if wires.is_empty() {
            self.gpu_preview_wires.clear();
            self.gpu_preview_block_wires.clear();
            self.gpu_preview_circles.clear();
            self.gpu_preview_ellipses.clear();
        } else {
            let partitioned = wire_arena::partition_wires(wires, depth_map);
            let mut non_analytical = partitioned.regular;
            non_analytical.extend(partitioned.mesh);
            self.gpu_preview_wires = if non_analytical.is_empty() {
                vec![]
            } else {
                WireGpu::from_run_refs_with_late_pass(
                    device,
                    queue,
                    &non_analytical,
                    depth_map,
                    false,
                    self.wire_const_bgl.as_ref(),
                    late,
                )
            };
            if !upload_analytical {
                self.gpu_preview_block_wires.clear();
                self.gpu_preview_circles.clear();
                self.gpu_preview_ellipses.clear();
                return;
            }
            // The preview partitioner takes nested/block wires out of the
            // ordinary buffer. Keep that geometry when STRETCH hides its source.
            self.gpu_preview_block_wires = BlockWireGpu::from_wires_impl(
                device,
                queue,
                &partitioned.instanced,
                depth_map,
                None,
                wire_gpu::BlockWireTarget {
                    const_bgl: &self.block_wire_const_bgl,
                    mode: self.block_wire_mode,
                },
                None,
                false,
                self.overlay_blocks.active(),
            ).0;
            self.gpu_preview_circles = if partitioned.circle_instances.is_empty() {
                vec![]
            } else {
                vec![CircleGpu::from_instances(
                    device,
                    queue,
                    "preview.circles",
                    &partitioned.circle_instances,
                )]
            };
            self.gpu_preview_ellipses = if partitioned.ellipse_instances.is_empty() {
                vec![]
            } else {
                vec![EllipseGpu::from_instances(
                    device,
                    queue,
                    "preview.ellipses",
                    &partitioned.ellipse_instances,
                )]
            };
        }
    }

    /// Upload the live grip-drag / command-preview SDF glyph quads. Re-uploaded
    /// every frame they're present, kept separate from the epoch-cached base
    /// text buffer so a drag never re-uploads the (potentially huge) resident
    /// text set — and so the dragged entity's glyphs (hidden from the base set
    /// while the drag is live) still reach the GPU each frame (issue #316).
    pub fn upload_preview_text(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        verts: &[text_gpu::TextVertex],
    ) {
        if verts.is_empty() {
            self.text_preview_gpu.clear();
            return;
        }
        // Ensure the glyph atlas exists / is current even when the base text
        // pass didn't run this frame (e.g. the dragged text is the only text).
        self.sync_text_atlas(device, queue);
        self.text_preview_gpu = text_gpu::upload_vertices(device, queue, verts);
    }

    // The math lives outside the GPU method so it can be unit-tested; see the
    // module test below.

    /// Whether a thread has found outlines the last frame lacked.
    pub fn silhouettes_due(&self) -> bool {
        self.silhouette_job.as_ref().is_some_and(|job| job.thread.is_finished())
    }

    /// The outlines of `sets` for the view of `key`. Where finding them is slow and the caller
    /// draws again once they are found (`later`), those drawn last stay until then while the
    /// view only zooms or slides: a zoom over a large assembly stopped for a tenth of a second
    /// each time it doubled.
    #[allow(clippy::too_many_arguments)]
    pub fn update_silhouettes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sets: &[std::sync::Arc<MeshLodSet>],
        mut key: SilhouetteKey,
        view_dir: glam::Vec3,
        mut min_size: f32,
        region: Option<SilhouetteRegion>,
        later: bool,
    ) {
        let source_key = (sets.as_ptr() as usize, sets.len(), key.1);
        let hold = silhouettes_hold(&self.silhouette_key, &key);
        if let Some(job) = self.silhouette_job.take().filter(|job| later && job.source_key == source_key) {
            if !job.thread.is_finished() {
                self.silhouette_job = Some(job);
                if hold {
                    return;
                }
                // The view turned: the sources at hand do until the thread's are.
                min_size = self.silhouette_detail.min_size;
                key.3 = min_size.to_bits();
            } else if let Ok((detail, chunks)) = job.thread.join() {
                // Not over the outlines of this very view, where a zoom turned back.
                if self.silhouette_key != key {
                    self.silhouette_detail = detail;
                    if silhouettes_hold(&job.key, &key) {
                        self.silhouette_chunks = chunks;
                        self.silhouette_key = job.key;
                    }
                }
            } else {
                self.silhouettes_slow = false;
            }
        }
        if self.silhouette_key == key {
            return;
        }
        let find = SilhouetteFind {
            view: view_dir.as_dvec3().normalize_or(glam::DVec3::NEG_Z),
            min_size,
            region,
        };
        #[cfg(not(target_arch = "wasm32"))]
        if later
            && self.silhouettes_slow
            && self.silhouette_source_key == source_key
            && silhouettes_hold(&self.silhouette_key, &key)
        {
            let (device, queue) = (device.clone(), queue.clone());
            let groups = std::sync::Arc::clone(&self.silhouette_source_groups);
            let detail = self.silhouette_detail.clone();
            let flight = SilhouetteFlight::new();
            let thread = std::thread::Builder::new().name("silhouettes".into()).spawn(move || {
                let _flight = flight;
                find_silhouettes(&device, &queue, &groups, detail, find)
            });
            if let Ok(thread) = thread {
                self.silhouette_job = Some(SilhouetteJob { key, source_key, thread });
                return;
            }
        }
        let new_source = self.silhouette_source_key != source_key;
        let started = iced::time::Instant::now();
        self.upload_silhouettes(device, queue, sets, source_key, find);
        let slow = started.elapsed() >= SLOW_SILHOUETTES;
        self.silhouettes_slow = slow || (self.silhouettes_slow && !new_source);
        self.silhouette_key = key;
    }

    /// Rebuild view-dependent silhouette lines through the kernel.
    fn upload_silhouettes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sets: &[std::sync::Arc<MeshLodSet>],
        source_key: (usize, usize, u64),
        find: SilhouetteFind,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        use crate::scene::pipeline::mesh_gpu::SilhouetteInstance;
        let chunk_bytes = gpu_budget::buffer_budget(device);
        if self.silhouette_source_key != source_key {
            let mut slots = rustc_hash::FxHashMap::default();
            let mut groups: Vec<Vec<&std::sync::Arc<MeshLodSet>>> = Vec::new();
            for (index, set) in sets.iter().enumerate() {
                let color = set
                    .edge_color
                    .or_else(|| set.display_color())
                    .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let key = match (&set.instance_source, set.instance_transform) {
                    (Some(source), Some(transform)) => {
                        let matrix = &transform.matrix.m;
                        (
                            true,
                            source.key(),
                            [
                                matrix[0][0].to_bits(),
                                matrix[0][1].to_bits(),
                                matrix[0][2].to_bits(),
                                matrix[1][0].to_bits(),
                                matrix[1][1].to_bits(),
                                matrix[1][2].to_bits(),
                                matrix[2][0].to_bits(),
                                matrix[2][1].to_bits(),
                                matrix[2][2].to_bits(),
                            ],
                            color.map(f32::to_bits),
                        )
                    }
                    _ => (false, index as u64, [0; 9], color.map(f32::to_bits)),
                };
                let slot = *slots.entry(key).or_insert_with(|| {
                    let slot = groups.len();
                    groups.push(Vec::new());
                    slot
                });
                groups[slot].push(set);
            }

            let prepare_group = |group: Vec<&std::sync::Arc<MeshLodSet>>| {
                let source = *group.first()?;
                let translation = |set: &crate::scene::model::mesh_model::MeshLodSet| {
                    set.instance_transform.map_or([0.0; 3], |transform| {
                        let matrix = &transform.matrix.m;
                        [matrix[0][3], matrix[1][3], matrix[2][3]]
                    })
                };
                let base = translation(source);
                let instances: Vec<SilhouetteInstance> = group
                    .iter()
                    .map(|set| {
                        let placement = translation(set);
                        let delta = [
                            placement[0] - base[0],
                            placement[1] - base[1],
                            placement[2] - base[2],
                        ];
                        let high = delta.map(|value| value as f32);
                        let order = set
                            .entity_handle()
                            .and_then(|handle| self.mesh_orders.get(&handle).copied())
                            .unwrap_or(0.0);
                        SilhouetteInstance {
                            translation: high,
                            translation_low: [
                                (delta[0] - high[0] as f64) as f32,
                                (delta[1] - high[1] as f64) as f32,
                                (delta[2] - high[2] as f64) as f32,
                                order + mesh_gpu::backdrop_order(set.backdrop),
                            ],
                        }
                    })
                    .collect();
                let max_instances = chunk_bytes / std::mem::size_of::<SilhouetteInstance>();
                let instance_buffers = instances
                    .chunks(max_instances.max(1))
                    .map(|instances| {
                        (
                            gpu_upload::upload_buffer(
                                device,
                                queue,
                                "mesh.silhouette.instances",
                                instances,
                                wgpu::BufferUsages::VERTEX,
                            ),
                            instances.len() as u32,
                        )
                    })
                    .collect();
                let placement = source.instance_transform.map(|transform| {
                    let origin = transform.apply(document::types::Vector3::ZERO);
                    crate::scene::model::silhouette::Placement {
                        vectors: [
                            transform.apply_rotation(document::types::Vector3::UNIT_X),
                            transform.apply_rotation(document::types::Vector3::UNIT_Y),
                            transform.apply_rotation(document::types::Vector3::UNIT_Z),
                        ]
                        .map(|vector| [vector.x, vector.y, vector.z]),
                        origin: [origin.x, origin.y, origin.z],
                    }
                });
                let outline = match placement {
                    Some(placement) if !placement.rigid() => SilhouetteOutline::Moved(
                        silhouette_generators(source)
                            .iter()
                            .filter_map(|generator| {
                                generator.source.transformed(placement.vectors, placement.origin)
                            })
                            .collect(),
                    ),
                    placement => {
                        SilhouetteOutline::Shared(std::sync::Arc::clone(source), placement)
                    }
                };
                // The outline is drawn as an edge, so it takes the colour the
                // feature edges get (the edge colour adapted to the background,
                // through the visual style); the face colour left a light
                // body's outline white on a white sheet.
                let edge_base = source
                    .edge_color
                    .or_else(|| source.display_color())
                    .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let color = source
                    .visual_style
                    .as_ref()
                    .map_or(edge_base, |style| style.edge_color(edge_base));
                let ([x0, y0, x1, y1], [z0, z1]) = (source.world_aabb, source.z_aabb);
                Some(SilhouetteSourceGroup {
                    color,
                    size: glam::Vec3::new(x1 - x0, y1 - y0, z1 - z0).length(),
                    outline,
                    boxes: group
                        .iter()
                        .map(|set| {
                            let ([x0, y0, x1, y1], [z0, z1]) = (set.world_aabb, set.z_aabb);
                            let low = glam::Vec3::new(x0, y0, z0).as_dvec3();
                            let high = glam::Vec3::new(x1, y1, z1).as_dvec3();
                            ((low + high) * 0.5, (high - low) * 0.5)
                        })
                        .collect(),
                    instance_buffers,
                })
            };
            let groups = groups.into_iter().filter_map(prepare_group).collect();
            self.silhouette_source_groups = std::sync::Arc::new(groups);
            self.silhouette_source_key = source_key;
            self.silhouette_detail = Default::default();
        }
        let detail = std::mem::take(&mut self.silhouette_detail);
        let (detail, chunks) = find_silhouettes(device, queue, &self.silhouette_source_groups, detail, find);
        self.silhouette_detail = detail;
        self.silhouette_chunks = chunks;
        if let Some(started) = perf_started {
            crate::perf_record!(
                "[perf] silhouettes {:>7.1}ms sets={} sources={} source_vertices={} chunks={}",
                started.elapsed().as_secs_f64() * 1000.0,
                sets.len(),
                self.silhouette_source_groups.len(),
                self.silhouette_chunks.iter().map(|chunk| chunk.vertices.len()).sum::<usize>(),
                self.silhouette_chunks.len(),
            );
        }
    }

    /// Upload this content viewport's non-rectangular clip boundary as a
    /// triangle-fan vertex buffer in render-target NDC. The boundary is already
    /// projected (paper shape → the same visible-sub-rect crop as the content),
    /// so the mask pipeline stamps it straight into the stencil with `Invert`
    /// (even-odd fill → interior marked, any convexity). Empty input clears the
    /// boundary so the viewport renders unclipped (its render rectangle clips).
    pub fn upload_clip_boundary(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        boundary_ndc: &[[f32; 2]],
    ) {
        if boundary_ndc.len() < 3 {
            self.clip_boundary = None;
            return;
        }
        // Triangle fan (p0, pi, pi+1).
        let mut verts: Vec<f32> = Vec::with_capacity((boundary_ndc.len() - 2) * 6);
        for i in 1..boundary_ndc.len() - 1 {
            for &p in &[boundary_ndc[0], boundary_ndc[i], boundary_ndc[i + 1]] {
                verts.extend_from_slice(&[p[0], p[1]]);
            }
        }
        if verts.is_empty() {
            self.clip_boundary = None;
            return;
        }
        let vbuf = gpu_upload::upload_buffer(
            device,
            queue,
            "clip_boundary.vbuf",
            &verts,
            wgpu::BufferUsages::VERTEX,
        );
        self.clip_boundary = Some((vbuf, (verts.len() / 2) as u32));
    }

    pub(in crate::scene) fn choose_block_lod(
        &mut self,
        step: Option<i32>,
        now: wire_lod::Now,
    ) -> u64 {
        let window = self
            .overlay_blocks
            .use_lod
            .then_some((self.overlay_id, self.gpu_overlay_block_wires.as_slice()));
        self.block_lod
            .choose(&self.gpu_block_wires, window, step, now)
    }

    /// The layout a block level's bind group is made with: the arena's
    /// constants and the level's segments. `None` in packed mode, which has
    /// no levels.
    pub(in crate::scene) fn block_lod_layout(&self) -> Option<&wgpu::BindGroupLayout> {
        self.block_wire_mode
            .uses_storage()
            .then_some(&self.block_wire_const_bgl)
    }

    /// Per-frame visibility refresh for the batched hatch path: the
    /// Phase 2.3 frustum cull and the dot of a fill under 2 px
    /// ([`hatch_fill_state`]), pushed through to the GPU
    /// `visibility_buffer`. The vertex shader maps 0 → out-of-NDC clip,
    /// so the rasterizer culls the primitive before any fragment runs,
    /// and 2 → the fill's dot.
    pub fn compute_hatch_lod(
        &mut self,
        queue: &wgpu::Queue,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
    ) {
        let view = HatchLodView {
            view_rot,
            eye,
            clip: [clip_w, clip_h],
            fills: [
                self.hatch_gpu.resident_generation(),
                self.hatch_translucent_gpu.resident_generation(),
            ],
        };
        // A pan in a parallel view leaves the last pass's answers standing
        // until it moves past the offscreen margin: skip the walk over every
        // fill and the upload of the masks.
        if self.hatch_lod_view.is_some_and(|last| last.still_holds(&view)) {
            return;
        }
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        let visible = |cull: [f64; 4], size: [f64; 4]| {
            hatch_fill_state(cull, size, view_rot, eye, clip_w, clip_h)
        };
        let instance_count = self.hatch_gpu.update_visibility(queue, visible)
            + self.hatch_translucent_gpu.update_visibility(queue, visible);
        self.hatch_lod_view = Some(view);
        if instance_count == 0 {
            return;
        }
        if let Some(started) = perf_started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms >= 1.0 {
                crate::perf_record!(
                    "[perf] hatch-lod {:>7.1}ms instances={}",
                    elapsed_ms,
                    instance_count,
                );
            }
        }
    }

    /// Per-frame wipeout frustum-skip flag (Phase 2.3). Mirrors
    /// `compute_hatch_lod`'s frustum branch. No sub-pixel skip:
    /// wipeouts mask, so dropping a sub-pixel one wouldn't be wrong
    /// but also wouldn't pay off — they're usually few.
    pub fn compute_wipeout_lod(
        &mut self,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
    ) {
        self.wipeout_skip_flags = self
            .gpu_wipeouts
            .iter()
            .map(|h| aabb_offscreen(h.world_aabb.map(f64::from), view_rot, eye, clip_w, clip_h))
            .collect();
    }

    /// Whether the `wires` of the content `id` hold 3-D faces. Looked for once
    /// per content.
    pub(in crate::scene) fn faces_among_wires(
        &mut self,
        id: u64,
        wires: impl FnOnce() -> Option<std::sync::Arc<Vec<WireModel>>>,
    ) -> bool {
        if self.faces_among_wires.0 != id {
            if let Some(wires) = wires() {
                self.faces_among_wires = (id, face3d_gpu::hold_faces(&wires));
            }
        }
        self.faces_among_wires.1
    }

    /// Upload all 3DFACE entities as two batched GPU objects:
    /// - `gpu_face3d_fill`: filled triangles (1 buffer, 1 draw call)
    /// - `gpu_face3d_edges`: merged edge wires (1 buffer, 1 draw call)
    pub fn upload_face3d(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        face3d_wires: &[WireModel],
        all_wires: &[WireModel],
        wireframe_only: bool,
        show_2d_solid_fills: bool,
        view_dir: glam::Vec3,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        // Edge buffer is always built from `face3d_wires`, so 3DFACE
        // outlines stay on the screen regardless of mode.
        self.gpu_face3d_edges = WireGpu::from_batch(
            device,
            queue,
            face3d_wires,
            depth_map,
            self.wire_const_bgl.as_ref(),
        );
        self.see_through.faces = top_see_through(face3d_wires, depth_map);
        self.write_see_through(queue);
        // Fill buffer split: 3D quads + PolyfaceMesh / PolygonMesh face
        // tris go to `chunks_3d` (gated by `keep_3d_mesh_fills`);
        // 2D fills (text-LOD greek, MultiLeader background, dimension arrows) go to
        // `chunks_2d`. The 3-D wireframe additionally removes only legacy
        // planar SOLID interiors; HATCH is handled by a separate pass.
        let keep_3d_mesh_fills = !wireframe_only;
        let solid_fill_hidden = |wire: &WireModel| !show_2d_solid_fills && wire.fill_is_2d_solid;
        use crate::par::prelude::*;
        let has_any_2d_fill = all_wires
            .par_iter()
            .any(|w| !w.fill_tris.is_empty() && !w.fill_is_3d && !solid_fill_hidden(w));
        let has_any_3d_fill = !face3d_wires.is_empty() || face3d_gpu::hold_faces(all_wires);
        let has_fills = has_any_2d_fill || (keep_3d_mesh_fills && has_any_3d_fill);
        if !has_fills {
            self.gpu_face3d_fill = None;
        } else {
            self.gpu_face3d_fill = Some(Face3DGpu::from_wires(
                device,
                queue,
                face3d_wires,
                all_wires,
                keep_3d_mesh_fills,
                show_2d_solid_fills,
                view_dir,
                depth_map,
            ));
        }
        if let Some(started) = perf_started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms >= 1.0 {
                crate::perf_record!(
                    "[perf] face3d-upload {:>7.1}ms face-wires={} all-wires={}",
                    elapsed_ms,
                    face3d_wires.len(),
                    all_wires.len(),
                );
            }
        }
    }

    /// Whether a mesh whose edges are uploaded lies elsewhere in the draw
    /// order since (DRAWORDER, Undo). Looks only when the order changed.
    pub fn meshes_moved_in_order(
        &mut self,
        meshes: &[std::sync::Arc<MeshLodSet>],
        orders: &std::sync::Arc<crate::scene::slot_table::DrawDepthMap>,
    ) -> bool {
        let known = self.mesh_order_source.as_ref().and_then(std::sync::Weak::upgrade);
        if known.is_some_and(|known| std::sync::Arc::ptr_eq(&known, orders)) {
            return false;
        }
        self.mesh_order_source = Some(std::sync::Arc::downgrade(orders));
        let now: rustc_hash::FxHashMap<_, _> = meshes
            .iter()
            .filter_map(|set| Some((set.entity_handle()?, mesh_gpu::order_of(set, orders))))
            .collect();
        let moved = now
            .iter()
            .any(|(handle, order)| self.mesh_orders.get(handle).is_some_and(|before| before != order));
        self.mesh_orders = now;
        if moved {
            self.silhouette_source_key = Default::default();
            self.silhouette_key = NO_SILHOUETTE_KEY;
        }
        moved
    }

    /// Build the batched mesh buffers (a few large buffers for the whole solid
    /// set, drawn in a handful of calls). Selection/hover tint is intentionally
    /// not applied here — the batch is geometry-only and stays resident across
    /// camera moves and pick changes.
    pub fn upload_mesh_batch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meshes: &std::sync::Arc<MeshList>,
        orders: &std::sync::Arc<crate::scene::slot_table::DrawDepthMap>,
        cache: &mut MeshBatchCache,
    ) {
        let started = iced::time::Instant::now();
        // Release this slot's previous batch, then drop batches no slot draws.
        self.gpu_mesh_batch = Default::default();
        cache.retain(|_, (source, chunks)| {
            source.strong_count() > 0 && std::sync::Arc::strong_count(chunks) > 1
        });
        // Several viewports (and panes) showing the same mesh set share one
        // copy instead of each packing and uploading the whole drawing.
        let key = std::sync::Arc::as_ptr(meshes) as usize;
        let shared = cache.get(&key).and_then(|(source, chunks)| {
            source
                .upgrade()
                .is_some_and(|source| std::sync::Arc::ptr_eq(&source, meshes))
                .then(|| std::sync::Arc::clone(chunks))
        });
        let (chunks, triangles) = match shared {
            Some(chunks) => (chunks, 0),
            None => {
                let errors_before = gpu_errors_seen();
                let (mut chunks, triangles) = mesh_gpu::build_mesh_batch(device, queue, meshes, orders);
                mesh_gpu::upload_chunk_material_bind_groups(
                    device,
                    queue,
                    &self.mesh_material_bgl,
                    &mut chunks,
                );
                mesh_gpu::MeshUpload::stamp(&mut chunks);
                let chunks = std::sync::Arc::new(chunks);
                // A rejected upload must not be handed to the other slots.
                if gpu_errors_seen() == errors_before {
                    cache.insert(
                        key,
                        (
                            std::sync::Arc::downgrade(meshes),
                            std::sync::Arc::clone(&chunks),
                        ),
                    );
                }
                (chunks, triangles)
            }
        };
        let built_at = iced::time::Instant::now();
        self.mesh_ranges_by_handle.clear();
        self.index_mesh_ranges(&chunks, 0);
        self.mesh_highlight_draws.clear();
        self.cached_highlight_key = (u64::MAX, u64::MAX);
        self.meshes_moved_in_order(meshes, orders);
        self.gpu_mesh_dynamic.clear();
        self.mesh_disabled_chunks.clear();
        self.mesh_dynamic_handles.clear();
        self.gpu_mesh_batch = chunks;
        self.mesh_lod_levels.clear();
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
        let indexed_at = iced::time::Instant::now();
        if crate::perf::enabled() {
            let instances: u64 = self
                .gpu_mesh_batch
                .iter()
                .map(|chunk| chunk.instance_count as u64)
                .sum();
            let compact_chunks = self
                .gpu_mesh_batch
                .iter()
                .filter(|chunk| chunk.compact_vertices)
                .count();
            crate::perf_record!(
                "[perf] mesh-batch {:>7.1}ms build={:.1} index={:.1} sets={} chunks={} compact={} instances={} triangles={}",
                started.elapsed().as_secs_f64() * 1000.0,
                built_at.duration_since(started).as_secs_f64() * 1000.0,
                indexed_at.duration_since(built_at).as_secs_f64() * 1000.0,
                meshes.len(),
                self.gpu_mesh_batch.len(),
                compact_chunks,
                instances,
                triangles,
            );
        }
    }

    /// Note where the objects of `chunks[from..]` lie in the resident batch.
    fn index_mesh_ranges(&mut self, chunks: &[mesh_gpu::MeshBatchChunk], from: usize) {
        for (chunk_index, chunk) in chunks.iter().enumerate().skip(from) {
            for range in &chunk.highlight_ranges {
                self.mesh_ranges_by_handle
                    .entry(range.handle)
                    .or_default()
                    .push(MeshResidentRange {
                        chunk: chunk_index,
                        dynamic: false,
                        index_start: range.index_start,
                        index_count: range.index_count,
                        transparent: range.transparent,
                        instance_start: range.instance_start,
                        instance_count: range.instance_count,
                    });
            }
        }
    }

    fn rebuild_mesh_range_map(&mut self) {
        self.mesh_ranges_by_handle.clear();
        for (chunk_index, chunk) in self.gpu_mesh_batch.iter().enumerate() {
            if self.mesh_disabled_chunks.contains(&chunk_index) {
                continue;
            }
            for range in &chunk.highlight_ranges {
                self.mesh_ranges_by_handle
                    .entry(range.handle)
                    .or_default()
                    .push(MeshResidentRange {
                        chunk: chunk_index,
                        dynamic: false,
                        index_start: range.index_start,
                        index_count: range.index_count,
                        transparent: range.transparent,
                        instance_start: range.instance_start,
                        instance_count: range.instance_count,
                    });
            }
        }
        for (chunk_index, chunk) in self.gpu_mesh_dynamic.iter().enumerate() {
            for range in &chunk.highlight_ranges {
                self.mesh_ranges_by_handle
                    .entry(range.handle)
                    .or_default()
                    .push(MeshResidentRange {
                        chunk: chunk_index,
                        dynamic: true,
                        index_start: range.index_start,
                        index_count: range.index_count,
                        transparent: range.transparent,
                        instance_start: range.instance_start,
                        instance_count: range.instance_count,
                    });
            }
        }
        self.mesh_highlight_draws.clear();
        self.cached_highlight_key = (u64::MAX, u64::MAX);
    }

    /// Patch an entity-only geometry change without rebuilding the resident
    /// mesh set. Any 32 MiB static chunk containing a changed handle is retired;
    /// the current versions of all its handles are rebuilt into a small dynamic
    /// working set. A bounded threshold falls back to a full rebuild before the
    /// working set can grow into a second copy of the drawing.
    pub fn patch_mesh_batch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meshes: &std::sync::Arc<MeshList>,
        orders: &crate::scene::slot_table::DrawDepthMap,
        changes: &[(document::Handle, crate::scene::ChangeKind)],
        cache: &mut MeshBatchCache,
    ) -> bool {
        let started = iced::time::Instant::now();
        if self.gpu_mesh_batch.is_empty() || changes.is_empty() {
            return false;
        }
        let current_handles: rustc_hash::FxHashSet<_> = meshes
            .iter()
            .filter_map(|set| set.entity_handle())
            .collect();
        let changed: rustc_hash::FxHashSet<_> = changes
            .iter()
            .map(|(handle, _)| *handle)
            .filter(|handle| {
                current_handles.contains(handle)
                    || self.mesh_dynamic_handles.contains(handle)
                    || self
                        .gpu_mesh_batch
                        .iter()
                        .any(|chunk| chunk.handles.contains(handle))
            })
            .collect();
        if changed.is_empty() {
            return true;
        }
        let all_new = changed.iter().all(|handle| {
            !self.mesh_dynamic_handles.contains(handle)
                && !self
                    .gpu_mesh_batch
                    .iter()
                    .any(|chunk| chunk.handles.contains(handle))
        });
        if all_new {
            let uploads: Vec<_> = self.gpu_mesh_batch.iter().map(|chunk| chunk.upload).collect();
            let kept = mesh_gpu::chunks_kept_by_append(&uploads, changed.len(), |chunk| {
                !self.mesh_disabled_chunks.contains(&chunk)
            });
            if let Some(kept) = kept {
                return kept > 0
                    && self.append_mesh_batch(device, queue, meshes, orders, changed, kept, cache);
            }
        }
        for (chunk_index, chunk) in self.gpu_mesh_batch.iter().enumerate() {
            if chunk.handles.iter().any(|handle| changed.contains(handle)) {
                self.mesh_disabled_chunks.insert(chunk_index);
                self.mesh_dynamic_handles
                    .extend(chunk.handles.iter().copied());
            }
        }
        self.mesh_dynamic_handles.extend(changed.iter().copied());
        let disabled_limit = self.gpu_mesh_batch.len().div_ceil(2).max(8);
        if self.mesh_disabled_chunks.len() > disabled_limit
            || self.mesh_dynamic_handles.len() > 4096
        {
            return false;
        }
        let (mut chunks, _) = mesh_gpu::build_mesh_batch_filtered(
            device,
            queue,
            meshes,
            Some(&self.mesh_dynamic_handles),
            orders,
        );
        mesh_gpu::upload_chunk_material_bind_groups(
            device,
            queue,
            &self.mesh_material_bgl,
            &mut chunks,
        );
        self.gpu_mesh_dynamic = chunks;
        self.mesh_lod_levels.clear();
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
        self.rebuild_mesh_range_map();
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] mesh-patch {:>7.1}ms changed={} retired={} dynamic_handles={} dynamic_chunks={}",
                started.elapsed().as_secs_f64() * 1000.0,
                changed.len(),
                self.mesh_disabled_chunks.len(),
                self.mesh_dynamic_handles.len(),
                self.gpu_mesh_dynamic.len(),
            );
        }
        true
    }

    /// Pack the `added` objects into chunks of their own behind the first
    /// `kept` chunks, together with what the chunks after those hold. `false`
    /// when another slot packed this set already: the full path shares that.
    fn append_mesh_batch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meshes: &std::sync::Arc<MeshList>,
        orders: &crate::scene::slot_table::DrawDepthMap,
        added: rustc_hash::FxHashSet<document::Handle>,
        kept: usize,
        cache: &mut MeshBatchCache,
    ) -> bool {
        let started = iced::time::Instant::now();
        // What only this slot draws is not for the others.
        let shareable = self.mesh_disabled_chunks.is_empty() && self.mesh_dynamic_handles.is_empty();
        let key = std::sync::Arc::as_ptr(meshes) as usize;
        if shareable
            && cache.get(&key).and_then(|(source, _)| source.upgrade()).is_some_and(|source| {
                std::sync::Arc::ptr_eq(&source, meshes)
            })
        {
            return false;
        }
        let errors_before = gpu_errors_seen();
        let new_objects = added.len();
        let mut wanted = added;
        wanted.extend(
            self.gpu_mesh_batch[kept..]
                .iter()
                .flat_map(|chunk| chunk.handles.iter().copied()),
        );
        let (mut packed, _) =
            mesh_gpu::build_mesh_batch_filtered(device, queue, meshes, Some(&wanted), orders);
        mesh_gpu::upload_chunk_material_bind_groups(
            device,
            queue,
            &self.mesh_material_bgl,
            &mut packed,
        );
        mesh_gpu::MeshUpload::stamp(&mut packed);
        let repacked = kept < self.gpu_mesh_batch.len();
        let mut chunks = self.gpu_mesh_batch[..kept].to_vec();
        chunks.extend(packed);
        let chunks = std::sync::Arc::new(chunks);
        self.gpu_mesh_batch = std::sync::Arc::clone(&chunks);
        cache.retain(|_, (source, chunks)| {
            source.strong_count() > 0 && std::sync::Arc::strong_count(chunks) > 1
        });
        if shareable && gpu_errors_seen() == errors_before {
            cache.insert(
                key,
                (std::sync::Arc::downgrade(meshes), std::sync::Arc::clone(&chunks)),
            );
        }
        self.mesh_lod_levels.clear();
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
        if repacked {
            self.rebuild_mesh_range_map();
        } else {
            self.index_mesh_ranges(&chunks, kept);
            self.mesh_highlight_draws.clear();
            self.cached_highlight_key = (u64::MAX, u64::MAX);
        }
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] mesh-append {:>7.1}ms new={} packed={} chunks={} kept={}",
                started.elapsed().as_secs_f64() * 1000.0,
                new_objects,
                wanted.len(),
                chunks.len(),
                kept,
            );
        }
        true
    }

    /// Refresh selection/hover draw ranges. The overlay references resident
    /// chunk buffers; changing hover never allocates or uploads mesh geometry.
    pub fn update_mesh_highlight(
        &mut self,
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        edge_wires: &[WireModel],
        selected_edge_wires: &[WireModel],
    ) {
        // A solid picked by one edge or face highlights that part alone (its
        // wire carries the bare handle); any other fills the halo mask with
        // its faces, so the halo rings its outline only.
        let part_picked: rustc_hash::FxHashSet<document::Handle> = edge_wires
            .iter()
            .chain(selected_edge_wires)
            .filter_map(|wire| wire.name.parse::<u64>().ok())
            .map(document::Handle::new)
            .collect();
        self.mesh_highlight_handles = selected
            .iter()
            .chain(hovered)
            .filter(|handle| {
                self.mesh_ranges_by_handle.contains_key(handle) && !part_picked.contains(handle)
            })
            .copied()
            .collect();
        self.mesh_highlight_draws = Self::mesh_highlight_draws(
            &self.mesh_ranges_by_handle,
            selected,
            hovered,
            &part_picked,
        );
    }

    /// The highlight draws for the picked and the hovered solids: the resident
    /// ranges of each, leaving out `parts` (solids picked by one part).
    fn mesh_highlight_draws(
        ranges_by_handle: &rustc_hash::FxHashMap<document::Handle, Vec<MeshResidentRange>>,
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        parts: &rustc_hash::FxHashSet<document::Handle>,
    ) -> Vec<MeshHighlightDraw> {
        let mut out = Vec::new();
        for handle in selected
            .iter()
            .filter(|handle| !parts.contains(handle))
        {
            if let Some(ranges) = ranges_by_handle.get(handle) {
                out.extend(ranges.iter().copied().map(|range| MeshHighlightDraw {
                    range,
                    kind: MeshHighlightKind::Selected,
                }));
            }
        }
        for handle in hovered
            .iter()
            .filter(|handle| !selected.contains(handle) && !parts.contains(handle))
        {
            if let Some(ranges) = ranges_by_handle.get(handle) {
                out.extend(ranges.iter().copied().map(|range| MeshHighlightDraw {
                    range,
                    kind: MeshHighlightKind::Hover,
                }));
            }
        }
        Self::joined_highlight_draws(out)
    }

    /// Highlight draws that read the same buffers and follow one another, as
    /// one draw.
    ///
    /// Each reference of a block is a range of one instance and each solid a
    /// range of its own triangles, so with thousands of them picked the
    /// highlight was a draw call apiece on every frame, over solids that are
    /// drawn in a handful. What is drawn stays the same: the same triangles
    /// for the same instances, as often as they were listed.
    fn joined_highlight_draws(mut draws: Vec<MeshHighlightDraw>) -> Vec<MeshHighlightDraw> {
        draws.sort_unstable_by_key(|draw| {
            let range = &draw.range;
            (
                draw.kind == MeshHighlightKind::Hover,
                range.dynamic,
                range.chunk,
                range.transparent,
                range.index_start,
                range.index_count,
                range.instance_start,
                range.instance_count,
            )
        });
        let mut joined: Vec<MeshHighlightDraw> = Vec::with_capacity(draws.len());
        for draw in draws {
            let next = draw.range;
            let last = joined.last_mut().filter(|last| {
                last.kind == draw.kind
                    && last.range.dynamic == next.dynamic
                    && last.range.chunk == next.chunk
                    && last.range.transparent == next.transparent
            });
            if let Some(last) = last {
                let range = &mut last.range;
                // The same triangles, for the instances that follow.
                if range.index_start == next.index_start
                    && range.index_count == next.index_count
                    && range.instance_start.checked_add(range.instance_count)
                        == Some(next.instance_start)
                {
                    if let Some(count) = range.instance_count.checked_add(next.instance_count) {
                        range.instance_count = count;
                        continue;
                    }
                }
                // The triangles that follow, for the same instances.
                if range.instance_start == next.instance_start
                    && range.instance_count == next.instance_count
                    && range.index_count % 3 == 0
                    && range.index_start.checked_add(range.index_count) == Some(next.index_start)
                {
                    if let Some(count) = range.index_count.checked_add(next.index_count) {
                        range.index_count = count;
                        continue;
                    }
                }
            }
            joined.push(draw);
        }
        joined
    }

    /// Chooses each LOD chunk's opaque draws for this frame from the view of
    /// the last uniform upload. Call after the mesh batch is current; the
    /// GPU buffers are not touched.
    /// Draw every mesh at its full level of detail, as a plot does.
    pub(in crate::scene) fn draw_full_mesh_detail(&mut self) {
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
    }

    pub fn select_mesh_lods(&mut self) {
        let Some((view_rot, eye, viewport)) = self.mesh_lod_view else {
            self.mesh_lod_draws.clear();
            self.mesh_hidden_chunks.clear();
            return;
        };
        let mut levels = std::mem::take(&mut self.mesh_lod_levels);
        let mut draws = std::mem::take(&mut self.mesh_lod_draws);
        draws.clear();
        let mut hidden = std::mem::take(&mut self.mesh_hidden_chunks);
        hidden.clear();
        for (index, chunk) in self.active_mesh_chunks_indexed() {
            if chunk.bounds.is_some_and(|bounds| mesh_gpu::off_screen(bounds, &view_rot, eye)) {
                hidden.insert(index);
                continue;
            }
            if chunk.lod_entries.is_empty() || chunk.lod_index_buffers.len() != 2 {
                continue;
            }
            let current = levels.entry(index).or_default();
            if current.len() != chunk.lod_entries.len() {
                current.clear();
            }
            // Ranges per level; opaque draw order does not matter (depth
            // test), so each level's touching ranges merge into one draw.
            let mut per_level: [Vec<(u32, u32)>; 3] = Default::default();
            for (at, entry) in chunk.lod_entries.iter().enumerate() {
                let pixels = match chunk.instance_lod_bounds {
                    // Every instance draws one level: the one the largest
                    // of them needs where the chunk comes closest.
                    Some(bounds) => mesh_gpu::instance_lod_boxes(entry.aabb, bounds, eye)
                        .into_iter()
                        .map(|aabb| mesh_gpu::projected_diagonal(aabb, &view_rot, eye, viewport))
                        .fold(0.0, f32::max),
                    None => mesh_gpu::projected_diagonal(entry.aabb, &view_rot, eye, viewport),
                };
                let level = mesh_gpu::lod_level(pixels, current.get(at).copied());
                if at < current.len() {
                    current[at] = level;
                } else {
                    current.push(level);
                }
                let level = mesh_gpu::drawn_level(entry, level);
                let (start, count) = entry.ranges[level];
                match per_level[level].last_mut() {
                    Some(last) if last.0 + last.1 == start => last.1 += count,
                    _ => per_level[level].push((start, count)),
                }
            }
            draws.insert(
                index,
                per_level
                    .iter()
                    .enumerate()
                    .flat_map(|(level, ranges)| {
                        ranges
                            .iter()
                            .map(move |&(start, count)| (level as u8, start, count))
                    })
                    .collect(),
            );
        }
        levels.retain(|index, _| draws.contains_key(index));
        if crate::perf::enabled() {
            // What the opaque fills draw this frame: the parts at each level
            // and the triangles they come to, of those of every part in full.
            let mut parts = [0usize; 3];
            let (mut drawn, mut full) = (0u64, 0u64);
            for (index, chunk) in self.active_mesh_chunks_indexed() {
                let instances = u64::from(chunk.instance_count.max(1));
                full += u64::from(chunk.index_count / 3) * instances;
                if hidden.contains(&index) {
                    continue;
                }
                match draws.get(&index) {
                    Some(ranges) => {
                        for &(_, _, count) in ranges {
                            drawn += u64::from(count / 3) * instances;
                        }
                        for level in levels.get(&index).into_iter().flatten() {
                            parts[usize::from(*level).min(2)] += 1;
                        }
                    }
                    None => drawn += u64::from(chunk.index_count / 3) * instances,
                }
            }
            crate::perf_record!(
                "[perf] mesh-lod parts={}/{}/{} triangles={} of {}",
                parts[0],
                parts[1],
                parts[2],
                drawn,
                full,
            );
        }
        self.mesh_lod_levels = levels;
        self.mesh_lod_draws = draws;
        self.mesh_hidden_chunks = hidden;
    }

    /// The active chunks but those off the screen, as [`Self::select_mesh_lods`] last found them.
    fn shown_mesh_chunks_indexed(
        &self,
    ) -> impl Iterator<Item = (usize, &mesh_gpu::MeshBatchChunk)> {
        self.active_mesh_chunks_indexed()
            .filter(|(index, _)| !self.mesh_hidden_chunks.contains(index))
    }

    fn active_mesh_chunks_indexed(
        &self,
    ) -> impl Iterator<Item = (usize, &mesh_gpu::MeshBatchChunk)> {
        let dynamic_offset = self.gpu_mesh_batch.len();
        self.gpu_mesh_batch
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.mesh_disabled_chunks.contains(index))
            .chain(
                self.gpu_mesh_dynamic
                    .iter()
                    .enumerate()
                    .map(move |(index, chunk)| (dynamic_offset + index, chunk)),
            )
    }

    pub fn upload_hatches(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hatches: &[HatchModel],
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        let renderable_count = hatches
            .iter()
            .filter(|hatch| hatch.boundary.len() >= 3)
            .count();
        let (translucent, opaque): (Vec<HatchModel>, Vec<HatchModel>) = hatches
            .iter()
            .cloned()
            .partition(|hatch| hatch.color[3] < 0.999);
        self.hatch_gpu.upload(device, queue, &opaque);
        self.hatch_translucent_gpu
            .upload(device, queue, &translucent);
        self.see_through.hatches =
            translucent.iter().map(|hatch| hatch.draw_depth).fold(NOTHING_SEE_THROUGH, f32::max);
        self.write_see_through(queue);
        if let Some(started) = perf_started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms >= 1.0 {
                crate::perf_record!(
                    "[perf] hatch-upload {:>7.1}ms models={}",
                    elapsed_ms,
                    renderable_count,
                );
            }
        }
    }

    /// Show the resident fills `owner` uploaded for the same hatch set in
    /// another viewport; `false` leaves this slot to upload its own.
    pub(in crate::scene) fn share_hatches_from(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        owner: &Pipeline,
    ) -> bool {
        self.see_through.hatches = owner.see_through.hatches;
        self.write_see_through(queue);
        self.hatch_gpu.share_resident_from(device, queue, &owner.hatch_gpu)
            && self
                .hatch_translucent_gpu
                .share_resident_from(device, queue, &owner.hatch_translucent_gpu)
    }

    pub fn upload_preview_hatches(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hatches: &[HatchModel],
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        self.hatch_gpu.upload_preview(device, queue, hatches);
        self.refresh_slot_hatches(queue, false);
        let elapsed_ms = crate::perf::elapsed_ms(perf_started);
        if elapsed_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-preview-upload {elapsed_ms:.1}ms models={}",
                hatches.len(),
            );
        }
    }

    /// The halo wires into the mask, in their own colours, when they changed.
    /// `true` when the mask has to be drawn again.
    pub(in crate::scene) fn prepare_halo_wires(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &std::sync::Arc<Vec<WireModel>>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> bool {
        let unchanged = self.cached_halo_source.as_ref().is_some_and(|source| {
            std::sync::Arc::ptr_eq(source, wires) || (source.is_empty() && wires.is_empty())
        });
        if unchanged {
            return false;
        }
        self.cached_halo_source = Some(std::sync::Arc::clone(wires));
        if wires.is_empty() {
            self.gpu_halo_wires.clear();
            self.gpu_halo_circles.clear();
            self.gpu_halo_ellipses.clear();
            return true;
        }
        let partitioned = wire_arena::partition_wires(wires, depth_map);
        let mut lines = partitioned.regular;
        lines.extend(partitioned.mesh);
        self.gpu_halo_wires = if lines.is_empty() {
            vec![]
        } else {
            WireGpu::from_run_refs(device, queue, &lines, depth_map, false, self.wire_const_bgl.as_ref())
        };
        self.gpu_halo_circles = if partitioned.circle_instances.is_empty() {
            vec![]
        } else {
            vec![CircleGpu::from_instances(device, queue, "halo.circles", &partitioned.circle_instances)]
        };
        self.gpu_halo_ellipses = if partitioned.ellipse_instances.is_empty() {
            vec![]
        } else {
            vec![EllipseGpu::from_instances(device, queue, "halo.ellipses", &partitioned.ellipse_instances)]
        };
        true
    }

    /// The selected fills into the halo mask, when they changed. `true` when
    /// the mask has to be drawn again.
    pub(in crate::scene) fn prepare_selection_hatches(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hatches: &std::sync::Arc<Vec<HatchModel>>,
    ) -> bool {
        let unchanged = self.cached_selection_hatch_source.as_ref().is_some_and(|source| {
            std::sync::Arc::ptr_eq(source, hatches) || (source.is_empty() && hatches.is_empty())
        });
        if unchanged {
            return false;
        }
        self.hatch_gpu.upload_selection(device, queue, hatches);
        self.refresh_slot_hatches(queue, true);
        self.cached_selection_hatch_source = Some(std::sync::Arc::clone(hatches));
        true
    }

    /// The states of the selected (or preview) fills just uploaded, worked
    /// out for the view the resident fills' were ([`Self::compute_hatch_lod`]):
    /// the halo rings a fill drawn as a dot, and a tiny fill dragged in a
    /// preview shows, without a walk over the resident fills. Before the
    /// first visibility pass, that pass does it.
    fn refresh_slot_hatches(&mut self, queue: &wgpu::Queue, selected: bool) {
        let Some(view) = self.hatch_lod_view else {
            return;
        };
        let [clip_w, clip_h] = view.clip;
        self.hatch_gpu.update_slot_visibility(queue, selected, |cull, size| {
            hatch_fill_state(cull, size, view.view_rot, view.eye, clip_w, clip_h)
        });
    }

    pub fn upload_wipeouts(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wipeouts: &[HatchModel],
    ) {
        let renderable: Vec<HatchModel> = wipeouts
            .iter()
            .filter(|h| h.boundary.len() >= 3)
            .cloned()
            .collect();
        self.gpu_wipeouts = std::sync::Arc::new(WipeoutGpu::from_models(device, queue, &renderable, &self.wipeout_bgl1));
    }

    /// The wipeout buffers this slot draws, for another slot showing the
    /// same wipeouts (see [`Self::share_wipeouts`]).
    pub(in crate::scene) fn wipeout_buffers(&self) -> std::sync::Arc<Vec<WipeoutGpu>> {
        std::sync::Arc::clone(&self.gpu_wipeouts)
    }

    /// Draw the wipeouts another slot uploaded: each wipeout keeps a large
    /// boundary record, so a sheet's viewports uploading their own copies of
    /// one set took tens of megabytes apiece.
    pub(in crate::scene) fn share_wipeouts(&mut self, shared: std::sync::Arc<Vec<WipeoutGpu>>) {
        self.gpu_wipeouts = shared;
    }

    pub fn upload_images(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        images: &[ImageModel],
    ) {
        self.gpu_images = ImageGpu::from_models(device, queue, images, &self.image_bgl1);
    }

    pub(in crate::scene) fn upload_live_map(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        map: Option<&crate::scene::live_map::MapInView>,
        uniforms: &Uniforms,
    ) {
        self.gpu_live_map
            .upload(device, queue, &self.live_map_pipeline, map, uniforms.view_rot, uniforms.eye());
    }

    pub fn upload_point_clouds(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        set: &crate::scene::model::point_cloud::PointCloudSet,
    ) {
        self.gpu_point_clouds.upload(device, queue, set);
    }

    pub fn set_point_cloud_view(
        &mut self,
        queue: &wgpu::Queue,
        light: [f32; 12],
        clip: &[[f32; 4]],
    ) {
        self.gpu_point_clouds.set_view(queue, light, clip);
    }

    /// The text this slot draws, for another slot showing the same document
    /// text and block text to draw as well (see [`Self::share_text`]).
    pub(in crate::scene) fn text_buffers(&self) -> SharedText {
        SharedText {
            atlas: self.text_atlas_gpu.clone(),
            atlas_revision: self.text_atlas_revision,
            text: self.text_gpu.clone(),
            block_text: self.block_text_gpu.clone(),
        }
    }

    /// Draw the text another slot uploaded, so the vertex buffers and the
    /// glyph atlas are shared instead of uploaded once per viewport.
    pub(in crate::scene) fn share_text(&mut self, shared: SharedText) {
        self.text_atlas_gpu = shared.atlas;
        self.text_atlas_revision = shared.atlas_revision;
        self.text_gpu = shared.text;
        self.block_text_gpu = shared.block_text;
    }

    /// (Re)build the GPU glyph atlas from the shared CPU atlas when it changed
    /// since the last upload (new glyphs baked by the text collector).
    pub fn sync_text_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if let Ok(atlas) = crate::text::sdf_atlas::text_atlas().lock() {
            let revision = atlas.revision();
            if self.text_atlas_gpu.is_none() || self.text_atlas_revision != revision {
                let updated = self
                    .text_atlas_gpu
                    .as_ref()
                    .is_some_and(|gpu| gpu.update(queue, &atlas));
                if !updated {
                    self.text_atlas_gpu = Some(std::sync::Arc::new(text_gpu::TextAtlasGpu::upload(
                        device,
                        queue,
                        &atlas,
                        &self.text_atlas_bgl,
                    )));
                }
                self.text_atlas_revision = revision;
            }
        }
    }

    /// Upload the chunks of `text` this slot does not hold yet, and (re)build
    /// the GPU glyph atlas from the shared CPU atlas when it grew (new glyphs
    /// baked by the text collector).
    pub fn upload_text(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        text: &text_set::TextSet,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        self.sync_text_atlas(device, queue);
        let atlas_ms = crate::perf::elapsed_ms(perf_started);
        let held = std::mem::take(&mut self.text_gpu);
        self.text_gpu = text_gpu::upload_set(device, queue, text, &held);
        let elapsed_ms = crate::perf::elapsed_ms(perf_started);
        if elapsed_ms >= 1.0 {
            crate::perf_record!(
                "[perf] text-upload {elapsed_ms:>7.1}ms vertices={} chunks={} kept={} atlas={atlas_ms:.1}ms",
                text.vertices().count(),
                text.chunks.len(),
                self.text_gpu.iter().zip(&held).filter(|(now, held)| now.same_glyphs(held)).count(),
            );
        }
    }

    #[cfg(test)]
    pub(in crate::scene) fn block_text_instances(&self) -> Option<wgpu::Buffer> {
        self.block_text_gpu
            .first()
            .map(|text| text.instance_buffer.clone())
    }

    /// Upload the text of the blocks `wires` place.
    ///
    /// `hidden`: objects of `wires` whose block text is not drawn (those a
    /// viewport freezing layers hides of the shared base).
    pub fn upload_block_text(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        hidden: Option<&rustc_hash::FxHashSet<document::Handle>>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        self.block_text_gpu = match hidden {
            Some(hidden) => {
                let shown: Vec<&WireModel> = wires
                    .iter()
                    .filter(|wire| {
                        crate::scene::Scene::handle_from_wire_name(&wire.name)
                            .is_none_or(|handle| !hidden.contains(&handle))
                    })
                    .collect();
                text_gpu::upload_block_vertex_refs(device, queue, &shown, depth_map, None)
            }
            None => text_gpu::upload_block_vertices(device, queue, wires, depth_map),
        };
        let elapsed_ms = crate::perf::elapsed_ms(perf_started);
        if elapsed_ms >= 1.0 {
            crate::perf_record!(
                "[perf] block-text-upload {elapsed_ms:>7.1}ms batches={}",
                self.block_text_gpu.len(),
            );
        }
    }

    /// Whatever is bound at the frame group's shadow slot: the real depth
    /// target when this viewport casts shadows, the 1x1 placeholder otherwise.
    fn shadow_view(&self) -> &wgpu::TextureView {
        match &self.shadow_full {
            Some((_, view)) => view,
            None => &self.shadow_fallback_view,
        }
    }

    /// Rebuild the frame bind group from whatever this slot currently holds.
    ///
    /// Three things can change what belongs in it — a background image, an
    /// environment image, and whether the shadow target exists — and it used to
    /// be assembled inline at each. One builder means a shadow transition
    /// cannot forget the background the slot already had.
    fn rebuild_frame_bind_group(&mut self, device: &wgpu::Device) {
        let background_view = self
            .background_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let environment_view = self
            .environment_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut views = FrameViews {
            background: &background_view,
            environment: &environment_view,
            background_sampler: &self.background_sampler,
            shadow: self.shadow_view(),
            shadow_sampler: &self.shadow_sampler,
            mesh_depth: &self.mesh_depth_view,
            draw_order: &self.draw_order_buffer,
        };
        let frame = frame_bind_group(device, &self.frame_bgl, &self.uniform_buffer, &views);
        let selection = frame_bind_group(
            device,
            &self.frame_bgl,
            &self.selection_uniform_buffer,
            &views,
        );
        views.mesh_depth = &self.shadow_fallback_view;
        let mesh_depth = frame_bind_group(device, &self.frame_bgl, &self.uniform_buffer, &views);
        self.uniform_bind_group = frame;
        self.selection_uniform_bind_group = selection;
        self.mesh_depth_bind_group = mesh_depth;
    }

    /// Allocate or drop the shadow target to match `shadow_enabled`.
    ///
    /// Only on a transition: the frame bind group has to be rebuilt with the
    /// new view, and a viewport that keeps its shadow setting should not pay
    /// for that every frame.
    fn sync_shadow_target(&mut self, device: &wgpu::Device) {
        match (self.shadow_enabled, self.shadow_full.is_some()) {
            (true, false) => {
                let errors_before = gpu_errors_seen();
                let texture = create_shadow_texture(device, SHADOW_MAP_SIZE);
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                if gpu_errors_seen() == errors_before {
                    self.shadow_full = Some((texture, view));
                }
            }
            (false, true) => self.shadow_full = None,
            _ => return,
        }
        self.rebuild_frame_bind_group(device);
    }

    /// The share of the draw order this viewport keeps: 1 everywhere but in
    /// the 3-D wireframe ([`WIREFRAME_3D_DRAW_ORDER_SHARE`]); then 1 where
    /// the order alone sets the depth of the 2D (the 2-D wireframe: what is
    /// drawn later lies over what is drawn before it, whatever their heights),
    /// 2 where the view looks straight down in another style, so that the
    /// ground the drawing is made on hides none of it.
    pub fn set_draw_order_share(&self, queue: &wgpu::Queue, [share, seen]: [f32; 2]) {
        queue.write_buffer(
            &self.draw_order_buffer,
            0,
            bytemuck::cast_slice(&[share, seen]),
        );
    }

    /// Finds the see-through ones among the view's lines and its overlay's, each
    /// with the id of its content. `changed` is what an edit replaced since the
    /// content it names; a line that is no longer see-through is noticed at the
    /// next full look.
    pub(in crate::scene) fn note_see_through_wires(
        &mut self,
        queue: &wgpu::Queue,
        [content, overlay]: [(u64, &[WireModel]); 2],
        changed: Option<(u64, &crate::scene::WireGpuPatch)>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        depth_generation: u64,
    ) {
        let [known_content, known_overlay] = self.see_through.wires;
        let content_key = (content.0, depth_generation);
        let content_top = match (known_content, changed) {
            (Some((key, top)), _) if key == content_key => top,
            (Some((key, top)), Some((base, patch))) if key == (base, depth_generation) => patch
                .runs
                .values()
                .map(|run| top_see_through(run, depth_map))
                .fold(top, f32::max),
            _ => top_see_through(content.1, depth_map),
        };
        let overlay_key = (overlay.0, depth_generation);
        let overlay_top = match known_overlay {
            Some((key, top)) if key == overlay_key => top,
            _ => top_see_through(overlay.1, depth_map),
        };
        self.see_through.wires =
            [Some((content_key, content_top)), Some((overlay_key, overlay_top))];
        self.write_see_through(queue);
    }

    /// `draw_order_share.zw`: whether the view has see-through lines, and the
    /// highest place in the draw order of a see-through line or fill.
    fn write_see_through(&self, queue: &wgpu::Queue) {
        let line = self.see_through.top_line();
        let lines = if line > NOTHING_SEE_THROUGH { 1.0 } else { 0.0 };
        queue.write_buffer(
            &self.draw_order_buffer,
            8,
            bytemuck::cast_slice(&[lines, line.max(self.see_through.hatches)]),
        );
    }

    pub fn upload_uniforms(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uniforms: &Uniforms,
    ) {
        self.shadow_enabled = uniforms.shadow_params[0] > 0.5;
        self.meshes_hide_2d = uniforms.visual_style[1] >= 1.0;
        self.transparency_shown = uniforms.transparency_enable > 0.5;
        self.sync_shadow_target(device);
        let mut uniforms = *uniforms;
        if self.shadow_full.is_none() {
            uniforms.shadow_params[0] = 0.0;
        }
        let eye = |high: [f32; 3], low: [f32; 3]| {
            glam::DVec3::from(high.map(f64::from)) + glam::DVec3::from(low.map(f64::from))
        };
        self.mesh_lod_view = Some((
            uniforms.view_rot,
            eye(uniforms.eye_high, uniforms.eye_low),
            uniforms.viewport_size,
        ));
        let mut selection = uniforms;
        selection.transparency_enable = 1.0;
        // The selection pass draws the halo mask (see `halo_mask` in the
        // line shaders): widen encoded negative, dashes drawn solid.
        selection.highlight_widen = -(uniforms.highlight_widen.max(0.0) + 1.0);
        uniforms.highlight_widen = 0.0;
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
        queue.write_buffer(
            &self.selection_uniform_buffer,
            0,
            bytemuck::bytes_of(&selection),
        );
    }

    pub fn upload_background_images(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        background: Option<&crate::scene::model::image_model::DecodedImage>,
        environment: Option<&crate::scene::model::image_model::DecodedImage>,
    ) {
        let source_id = |image: Option<&crate::scene::model::image_model::DecodedImage>| {
            image
                .map(|image| std::sync::Arc::as_ptr(&image.pixels) as usize)
                .unwrap_or(0)
        };
        let background_id = source_id(background);
        let environment_id = source_id(environment);
        if background_id == self.background_source_id
            && environment_id == self.environment_source_id
        {
            return;
        }
        let upload = |label: &'static str,
                      image: Option<&crate::scene::model::image_model::DecodedImage>,
                      fallback: [u8; 4],
                      format: wgpu::TextureFormat| {
            let (width, height, pixels) = image
                .map(|image| (image.width, image.height, image.pixels.as_slice()))
                .unwrap_or((1, 1, fallback.as_slice()));
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                texture.as_image_copy(),
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * width.max(1)),
                    rows_per_image: Some(height.max(1)),
                },
                wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
            );
            texture
        };
        // The background image is drawn as it is, like the solid and gradient
        // colours (an sRGB view would darken it a second time); the
        // environment map stays sRGB for lighting.
        self.background_texture = upload(
            "background.texture",
            background,
            [0, 0, 0, 255],
            wgpu::TextureFormat::Rgba8Unorm,
        );
        self.environment_texture = upload(
            "environment.texture",
            environment,
            [128, 128, 128, 255],
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        self.rebuild_frame_bind_group(device);
        self.background_source_id = background_id;
        self.environment_source_id = environment_id;
    }

    /// Put 1 x 1 textures in place of a background or an environment image.
    ///
    /// The frame bind group samples them, so it is rebuilt to let the images
    /// go. Nothing samples the new ones: the reset ids make the next
    /// `upload_background_images` upload the images, or the 1 x 1 fallbacks,
    /// before a frame draws this slot again.
    fn release_background_images(&mut self, device: &wgpu::Device) {
        let one_texel = |texture: &wgpu::Texture| texture.width() == 1 && texture.height() == 1;
        if one_texel(&self.background_texture) && one_texel(&self.environment_texture) {
            return;
        }
        let placeholder = |label: &'static str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        self.background_texture = placeholder("background.placeholder");
        self.environment_texture = placeholder("environment.placeholder");
        self.rebuild_frame_bind_group(device);
        self.background_source_id = usize::MAX;
        self.environment_source_id = usize::MAX;
    }

    /// Write the blit shader's UV crop uniform. Call in `prepare` (the only
    /// place with a `&Queue`) — `render` then just submits the draw call.
    pub fn upload_blit_uv(&self, queue: &wgpu::Queue, uv_offset: [f32; 2], uv_scale: [f32; 2]) {
        // The geometry passes render at `depth_texture_size` into the top-left
        // corner of the (possibly larger) `alloc_size` resolve texture, so the
        // rendered image occupies UV [0, render/alloc]. Scale the incoming crop
        // — computed in full-image-normalized units — down into that region.
        let fx = self.depth_texture_size.width as f32 / self.alloc_size.width.max(1) as f32;
        let fy = self.depth_texture_size.height as f32 / self.alloc_size.height.max(1) as f32;
        queue.write_buffer(
            &self.blit_uniform_buffer,
            0,
            bytemuck::cast_slice(&[
                uv_offset[0] * fx,
                uv_offset[1] * fy,
                uv_scale[0] * fx,
                uv_scale[1] * fy,
            ]),
        );
    }

    /// Write the halo strength and reach that follow the selection
    /// highlight opacity (0.1..1), halo width (0..14 px) and extra width
    /// (0..6 px) settings; the defaults (100 %, 8 px, 0 px) keep the 8 px
    /// halo, and the extra width adds to the halo width, together at least
    /// 1 px (both at 0 would draw nothing) and at most 14 px.
    /// Without `glow` (SELECTIONEFFECT 0) the highlighted objects are drawn
    /// in their highlight colour at that opacity instead, with no halo.
    /// `backdrop` is the plain colour the frame is cleared to: the halo stays
    /// behind whatever else the frame draws there. None (a background image,
    /// a clipped or transparent viewport) lays the halo over everything.
    pub fn upload_halo(
        &self,
        queue: &wgpu::Queue,
        opacity: f32,
        widen: f32,
        halo: f32,
        glow: bool,
        backdrop: Option<[f32; 3]>,
    ) {
        let opacity = opacity.clamp(0.1, 1.0);
        let (strength, recolour) = if glow { (0.85 * opacity, 0.0) } else { (0.0, opacity) };
        let reach = (halo.clamp(0.0, 14.0) + widen.clamp(0.0, 6.0)).clamp(1.0, 14.0);
        self.halo_glow.store(glow, std::sync::atomic::Ordering::Relaxed);
        queue.write_buffer(
            &self.blit_uniform_buffer,
            16,
            bytemuck::cast_slice(&[strength, reach, recolour, 0.0f32]),
        );
        let [r, g, b] = backdrop.unwrap_or([0.0; 3]);
        let known = if backdrop.is_some() { 1.0 } else { 0.0 };
        queue.write_buffer(
            &self.blit_uniform_buffer,
            32,
            bytemuck::cast_slice(&[r, g, b, known]),
        );
    }

    /// The faces of the selected and hovered solids into the halo mask: the
    /// halo rings their outline on screen and leaves their edges and faces
    /// as the frame drew them.
    fn draw_mesh_highlights<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        // Drawn in the highlight colour, a solid's faces would cover it.
        if !self.halo_glow.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        // Selection / hover highlight reuses index ranges already
        // resident in the chunk buffers; hover never uploads geometry.
        for kind in [MeshHighlightKind::Selected, MeshHighlightKind::Hover] {
            if !self
                .mesh_highlight_draws
                .iter()
                .any(|draw| draw.kind == kind)
            {
                continue;
            }
            for draw in self
                .mesh_highlight_draws
                .iter()
                .filter(|draw| draw.kind == kind)
            {
                let chunk = if draw.range.dynamic {
                    self.gpu_mesh_dynamic.get(draw.range.chunk)
                } else {
                    self.gpu_mesh_batch.get(draw.range.chunk)
                };
                let Some(chunk) = chunk else {
                    continue;
                };
                if draw.range.index_count == 0 {
                    continue;
                }
                pass.set_pipeline(match (kind, chunk.compact_vertices) {
                    (MeshHighlightKind::Selected, false) => {
                        &self.mesh_selected_pipeline
                    }
                    (MeshHighlightKind::Selected, true) => {
                        &self.mesh_plain_selected_pipeline
                    }
                    (MeshHighlightKind::Hover, false) => &self.mesh_hover_pipeline,
                    (MeshHighlightKind::Hover, true) => &self.mesh_plain_hover_pipeline,
                });
                pass.set_bind_group(
                    1,
                    chunk
                        .material_bind_group
                        .as_ref()
                        .unwrap_or(&self.mesh_default_material_bind_group),
                    &[],
                );
                pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
                pass.set_vertex_buffer(1, chunk.instance_buffer.slice(..));
                if draw.range.transparent {
                    pass.set_index_buffer(
                        chunk.transp_index_buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                } else {
                    pass.set_index_buffer(
                        chunk.index_buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                }
                pass.draw_indexed(
                    draw.range.index_start
                        ..draw.range.index_start + draw.range.index_count,
                    0,
                    draw.range.instance_start
                        ..draw.range.instance_start + draw.range.instance_count,
                );
            }
        }
    }

    fn has_text(&self) -> bool {
        let mut chunks = self.text_gpu.iter().chain(&self.overlay_text_gpu);
        self.text_atlas_gpu.is_some()
            && (chunks.any(|chunk| !chunk.buffers.is_empty())
                || !self.block_text_gpu.is_empty()
                || !self.overlay_block_text_gpu.is_empty())
    }

    fn draw_text<'pass>(
        &'pass self,
        pass: &mut wgpu::RenderPass<'pass>,
        plain: &wgpu::RenderPipeline,
        in_blocks: &wgpu::RenderPipeline,
    ) {
        let Some(atlas) = self.text_atlas_gpu.as_ref().filter(|_| self.has_text()) else {
            return;
        };
        pass.set_pipeline(plain);
        pass.set_bind_group(1, &atlas.bind_group, &[]);
        for chunk in self.text_gpu.iter().chain(&self.overlay_text_gpu) {
            for text in &chunk.buffers {
                text.draw(pass);
            }
        }
        pass.set_pipeline(in_blocks);
        for text in self.block_text_gpu.iter().chain(&self.overlay_block_text_gpu) {
            text.draw(pass);
        }
    }

    fn draw_face3d_edges(&self, pass: &mut wgpu::RenderPass<'_>) {
        for edges in &self.gpu_face3d_edges {
            if edges.instance_count > 0 {
                draw_wire(pass, edges);
            }
        }
    }

    /// The lines, points, circles and ellipses of the drawing. `see_through`
    /// draws only what `line_pass` in draw_order.wgsl left for after the text.
    fn draw_lines(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        see_through: bool,
        show_3d_edges: bool,
        black_mesh_edges: bool,
    ) {
        let (wires, block_wires, circles, ellipses) = if see_through {
            (
                &self.wire_see_through_pipeline,
                &self.block_wire_see_through_pipeline,
                &self.circle_see_through_pipeline,
                &self.ellipse_see_through_pipeline,
            )
        } else {
            (
                &self.wire_pipeline,
                &self.block_wire_pipeline,
                &self.circle_pipeline,
                &self.ellipse_pipeline,
            )
        };
        // PolyfaceMesh / PolygonMesh outline edges live in `gpu_wires` (their
        // `WireModel` has both `points` and `fill_tris`). In FlatShaded /
        // GouraudShaded the user wants a clean shaded surface, so these
        // instances are skipped; the *WithEdges and pure wireframe modes draw
        // them. The black ones are all drawn in the first pass.
        let skipped = |mesh_edge: bool| {
            mesh_edge && (!show_3d_edges || (see_through && black_mesh_edges))
        };
        // `wire_black_pipeline` shares the wire layout, so the switch needs no
        // bind-group rebind.
        pass.set_pipeline(wires);
        let mut black_active = false;
        let (regular, late, blocks) = match &self.plan_preview {
            Some((_, plan)) if self.drawing_plan => (&plan.wires, &plan.late, &plan.block_wires),
            _ => (&self.gpu_overlay_wires, &self.gpu_overlay_late, &self.gpu_overlay_block_wires),
        };
        let overlay = if see_through { late } else { regular };
        for wire in self.gpu_wires.iter().chain(overlay) {
            if wire.instance_count == 0 || skipped(wire.is_3d_mesh_edge) {
                continue;
            }
            let use_black = black_mesh_edges && wire.is_3d_mesh_edge;
            if use_black != black_active {
                pass.set_pipeline(if use_black { &self.wire_black_pipeline } else { wires });
                black_active = use_black;
            }
            draw_wire(pass, wire);
        }
        if !see_through {
            self.points.draw(pass, &self.point_pipeline);
        }
        pass.set_pipeline(block_wires);
        let mut block_black_active = false;
        let mut bound_arena = None;
        let mut in_run = false;
        let mut rest: [&[BlockWireGpu]; 2] = [&self.gpu_block_wires, blocks];
        loop {
            let list = usize::from(rest[0].is_empty());
            let Some(wire) = rest[list].first() else {
                break;
            };
            // Small batches side by side go in one command.
            if let (Some(runs), Some(pipelines)) = (&wire.arena.runs, &self.block_run_pipelines) {
                if let Some(run) = runs.starting_at(rest[list]) {
                    rest[list] = &rest[list][runs.len(run)..];
                    let level = self.block_lod.level_of_arena(wire);
                    let level = level.and_then(|level| level.runs.as_ref());
                    if !see_through || runs.see_through(run) {
                        if !in_run {
                            pass.set_pipeline(&pipelines[usize::from(see_through)]);
                            in_run = true;
                        }
                        runs.draw(pass, run, level, self.block_view);
                    }
                    continue;
                }
            }
            rest[list] = &rest[list][1..];
            // A block draw shares one constant, even when it combines definitions.
            if wire.instance_count == 0
                || skipped(wire.is_3d_mesh_edge)
                || (see_through && wire.geometry.constant.color[3] == 1.0)
            {
                continue;
            }
            let use_black = black_mesh_edges && wire.is_3d_mesh_edge;
            if std::mem::take(&mut in_run) || use_black != block_black_active {
                pass.set_pipeline(if use_black {
                    &self.block_wire_black_pipeline
                } else {
                    block_wires
                });
                block_black_active = use_black;
            }
            // A drawing can hold thousands of batches in a few arenas.
            let arena = std::sync::Arc::as_ptr(&wire.arena);
            if bound_arena != Some(arena) {
                bind_block_arena(pass, wire);
                bound_arena = Some(arena);
            }
            if let Some((level, range)) = self.block_lod.level_of(wire) {
                draw_block_wire_level(pass, wire, level, range);
            } else if let (Some(index), Some(view)) = (&wire.arena.draw_bounds, self.block_view) {
                let mut bound = false;
                let vertices = wire.first_vertex..wire.first_vertex + wire.vertex_count;
                index.visible(wire.lod_batch as usize, vertices, view, |run| {
                    if !bound {
                        pass.set_bind_group(1, wire.arena.bind_group.as_ref(), &[wire.const_offset]);
                        bound = true;
                    }
                    pass.draw(run, wire.first_instance..wire.first_instance + wire.instance_count);
                });
            } else {
                draw_block_wire(pass, wire);
            }
        }
        // Analytical GPU circles and ellipses (instanced screen-space quads)
        pass.set_pipeline(circles);
        for cg in self.gpu_circles.iter().chain(&self.gpu_overlay_circles) {
            if cg.instance_count > 0 {
                pass.set_vertex_buffer(0, cg.instance_buffer.slice(..));
                pass.draw(0..6, 0..cg.instance_count);
            }
        }
        pass.set_pipeline(ellipses);
        for eg in self.gpu_ellipses.iter().chain(&self.gpu_overlay_ellipses) {
            if eg.instance_count > 0 {
                pass.set_vertex_buffer(0, eg.instance_buffer.slice(..));
                pass.draw(0..6, 0..eg.instance_count);
            }
        }
    }

    /// How many draws a frame of this view takes, by kind, for the performance
    /// log: the time to encode a frame grows with them.
    pub fn draw_counts(&self) -> String {
        let blocks = [&self.gpu_block_wires[..], &self.gpu_overlay_block_wires];
        let block_draws: usize = blocks
            .into_iter()
            .map(|list| match self.block_run_pipelines {
                Some(_) => block_runs::BlockRuns::draw_count(list),
                None => list.iter().filter(|wire| wire.instance_count > 0).count(),
            })
            .sum();
        let text: usize =
            self.text_gpu.iter().chain(&self.overlay_text_gpu).map(|chunk| chunk.buffers.len()).sum();
        format!(
            "wires={} blocks={} circles={} ellipses={} text={} hatches={} images={} meshes={} edges={}",
            self.gpu_wires.len() + self.gpu_overlay_wires.len(),
            block_draws,
            self.gpu_circles.len() + self.gpu_overlay_circles.len(),
            self.gpu_ellipses.len() + self.gpu_overlay_ellipses.len(),
            text + self.block_text_gpu.len() + self.overlay_block_text_gpu.len(),
            if self.skip_hatch_frame { 0 } else { self.hatch_gpu.draw_count() },
            self.gpu_images.len(),
            self.shown_mesh_chunks_indexed().count(),
            self.gpu_face3d_edges.len(),
        )
    }

    /// The solids' faces and edges in the halo mask.
    fn has_solid_highlights(&self) -> bool {
        !self.solid_edges.is_empty() || !self.mesh_highlight_draws.is_empty()
    }

    fn has_wire_highlights(&self) -> bool {
        self.has_solid_highlights() || self.has_line_highlights()
    }

    /// Everything else in the halo mask.
    fn has_line_highlights(&self) -> bool {
        !self.gpu_selected_wires.is_empty()
            || !self.gpu_selected_block_wires.is_empty()
            || !self.gpu_selected_circles.is_empty()
            || !self.gpu_selected_ellipses.is_empty()
            || !self.text_highlight_gpu.is_empty()
            || !self.block_text_highlight_gpu.is_empty()
            || self.hatch_gpu.has_selection()
            || !self.gpu_halo_wires.is_empty()
            || !self.gpu_halo_circles.is_empty()
            || !self.gpu_halo_ellipses.is_empty()
            || self.points.has_highlights()
    }

    fn render_wire_highlights(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        raster: Rectangle,
        stencil_ref: u32,
        occluded: bool,
        overlay: Option<&wgpu::TextureView>,
        (solids, lines): (bool, bool),
    ) {
        let multisampled = msaa_samples() > 1;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("selection_xray.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: if multisampled {
                    &self.msaa_view
                } else {
                    overlay.unwrap_or(&self.msaa_view)
                },
                depth_slice: None,
                resolve_target: overlay.filter(|_| multisampled),
                ops: wgpu::Operations {
                    load: if overlay.is_some() {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: if multisampled && overlay.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
        // Selected fills first: the halo rings their outline, the lines on
        // top keep theirs.
        if lines && self.hatch_gpu.has_selection() {
            self.hatch_gpu.draw_selection(&mut pass, &self.selection_uniform_bind_group, stencil_ref);
        }
        pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
        if solids {
            self.draw_mesh_highlights(&mut pass);
            pass.set_stencil_reference(stencil_ref);
            pass.set_pipeline(if occluded {
                &self.wire_selection_pipeline
            } else {
                &self.wire_xray_pipeline
            });
            for wire in &self.solid_edges.wires {
                draw_wire(&mut pass, wire);
            }
            pass.set_pipeline(if occluded {
                &self.block_wire_selection_pipeline
            } else {
                &self.block_wire_xray_pipeline
            });
            for wire in &self.solid_edges.blocks {
                if wire.instance_count > 0 {
                    bind_and_draw_block_wire(&mut pass, wire);
                }
            }
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            pass.set_pipeline(if occluded {
                &self.circle_selection_pipeline
            } else {
                &self.circle_xray_pipeline
            });
            for circles in &self.solid_edges.circles {
                pass.set_vertex_buffer(0, circles.instance_buffer.slice(..));
                pass.draw(0..6, 0..circles.instance_count);
            }
            pass.set_pipeline(if occluded {
                &self.ellipse_selection_pipeline
            } else {
                &self.ellipse_xray_pipeline
            });
            for ellipses in &self.solid_edges.ellipses {
                pass.set_vertex_buffer(0, ellipses.instance_buffer.slice(..));
                pass.draw(0..6, 0..ellipses.instance_count);
            }
        }
        if !lines {
            return;
        }
        // What a command points at, in its own halo colour.
        if !self.gpu_halo_wires.is_empty() {
            pass.set_pipeline(&self.wire_xray_pipeline);
            for wire in &self.gpu_halo_wires {
                if wire.instance_count > 0 {
                    if let Some(bg) = &wire.const_bind_group {
                        pass.set_bind_group(1, bg.as_ref(), &[]);
                    }
                    pass.set_vertex_buffer(0, wire.instance_buffer.slice(..));
                    pass.draw(0..6, wire.first_instance..wire.first_instance + wire.instance_count);
                }
            }
        }
        if !self.gpu_halo_circles.is_empty() {
            pass.set_pipeline(&self.circle_xray_pipeline);
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            for circles in &self.gpu_halo_circles {
                pass.set_vertex_buffer(0, circles.instance_buffer.slice(..));
                pass.draw(0..6, 0..circles.instance_count);
            }
        }
        if !self.gpu_halo_ellipses.is_empty() {
            pass.set_pipeline(&self.ellipse_xray_pipeline);
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            for ellipses in &self.gpu_halo_ellipses {
                pass.set_vertex_buffer(0, ellipses.instance_buffer.slice(..));
                pass.draw(0..6, 0..ellipses.instance_count);
            }
        }
        pass.set_stencil_reference(stencil_ref);
        if !self.gpu_selected_wires.is_empty() {
            pass.set_pipeline(if occluded {
                &self.wire_selection_pipeline
            } else {
                &self.wire_xray_pipeline
            });
            for wire in &self.gpu_selected_wires {
                if wire.instance_count > 0 {
                    if let Some(bg) = &wire.const_bind_group {
                        pass.set_bind_group(1, bg.as_ref(), &[]);
                    }
                    pass.set_vertex_buffer(0, wire.instance_buffer.slice(..));
                    pass.draw(
                        0..6,
                        wire.first_instance..wire.first_instance + wire.instance_count,
                    );
                }
            }
        }
        self.points.draw_highlights(
            &mut pass,
            if occluded { &self.point_selection_pipeline } else { &self.point_xray_pipeline },
        );
        if !self.gpu_selected_block_wires.is_empty() {
            pass.set_pipeline(if occluded {
                &self.block_wire_selection_pipeline
            } else {
                &self.block_wire_xray_pipeline
            });
            for wire in &self.gpu_selected_block_wires {
                if wire.instance_count == 0 {
                    continue;
                }
                bind_and_draw_block_wire(&mut pass, wire);
            }
        }
        if !self.gpu_selected_circles.is_empty() {
            pass.set_pipeline(if occluded {
                &self.circle_selection_pipeline
            } else {
                &self.circle_xray_pipeline
            });
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            for cg in &self.gpu_selected_circles {
                if cg.instance_count > 0 {
                    pass.set_vertex_buffer(0, cg.instance_buffer.slice(..));
                    pass.draw(0..6, 0..cg.instance_count);
                }
            }
        }
        if !self.gpu_selected_ellipses.is_empty() {
            pass.set_pipeline(if occluded {
                &self.ellipse_selection_pipeline
            } else {
                &self.ellipse_xray_pipeline
            });
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            for eg in &self.gpu_selected_ellipses {
                if eg.instance_count > 0 {
                    pass.set_vertex_buffer(0, eg.instance_buffer.slice(..));
                    pass.draw(0..6, 0..eg.instance_count);
                }
            }
        }
        if let Some(atlas) = &self.text_atlas_gpu {
            if !self.text_highlight_gpu.is_empty() {
                pass.set_pipeline(&self.text_highlight_pipeline);
                pass.set_bind_group(1, &atlas.bind_group, &[]);
                for text in &self.text_highlight_gpu {
                    text.draw(&mut pass);
                }
            }
        }
        if let Some(atlas) = &self.text_atlas_gpu {
            if !self.block_text_highlight_gpu.is_empty() {
                pass.set_pipeline(&self.block_text_highlight_pipeline);
                pass.set_bind_group(1, &atlas.bind_group, &[]);
                for text in &self.block_text_highlight_gpu {
                    text.draw(&mut pass);
                }
            }
        }
    }

    /// The points of the clouds, over what `color` keeps of the view.
    fn draw_point_clouds(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        raster: Rectangle,
        stencil_ref: u32,
        color: wgpu::LoadOp<wgpu::Color>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("point_cloud.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.msaa_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: color,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
        pass.set_pipeline(&self.point_cloud_pipeline);
        pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        pass.set_stencil_reference(stencil_ref);
        self.gpu_point_clouds.draw(&mut pass);
    }

    /// Render geometry at its fractional pixel rectangle and blit the resolve
    /// to `surface_dest` on the swap-chain. The UV crop is read from the
    /// blit uniform buffer (written by `upload_blit_uv` during `prepare`)
    /// so a viewport that hangs off the canvas still composites the correct
    /// sub-rectangle to the visible portion of the surface.
    /// Pass 0: the depth of the filled meshes and 3-D faces, into
    /// `mesh_depth_view`, before any 2D is drawn. Draw order moves 2D towards
    /// the camera to sort it among itself, by far more than a model's height;
    /// the 2D shaders check their real depth against this one, so the meshes in
    /// front still hide them. Faces drawn as wires or see-through hide nothing:
    /// the target is only cleared. A hidden-line view hides with every face,
    /// the way its own depth pass does; a shaded one with the opaque faces it
    /// fills.
    fn draw_mesh_depth(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        raster: Rectangle,
        mesh_wireframe: bool,
        hidden_line: bool,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mesh_depth.render_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.mesh_depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if mesh_wireframe || !self.meshes_hide_2d {
            return;
        }
        pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
        pass.set_bind_group(0, &self.mesh_depth_bind_group, &[]);
        for (index, c) in self.shown_mesh_chunks_indexed() {
            pass.set_pipeline(if c.compact_vertices {
                &self.mesh_plain_occluder_pipeline
            } else {
                &self.mesh_occluder_pipeline
            });
            pass.set_bind_group(
                1,
                c.material_bind_group
                    .as_ref()
                    .unwrap_or(&self.mesh_default_material_bind_group),
                &[],
            );
            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
            if hidden_line && c.transp_index_count != 0 {
                pass.set_index_buffer(c.transp_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..c.transp_index_count, 0, 0..c.instance_count);
            }
            if c.index_count == 0 {
                continue;
            }
            // The same levels of detail the fill pass draws, so a line on a
            // face meets the face it is drawn on.
            match self.mesh_lod_draws.get(&index).filter(|_| !hidden_line) {
                None => {
                    pass.set_index_buffer(c.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..c.index_count, 0, 0..c.instance_count);
                }
                Some(draws) => {
                    let mut bound = None;
                    for &(level, start, count) in draws {
                        if bound != Some(level) {
                            let buffer = match level {
                                0 => &c.index_buffer,
                                level => &c.lod_index_buffers[level as usize - 1],
                            };
                            pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
                            bound = Some(level);
                        }
                        pass.draw_indexed(start..start + count, 0, 0..c.instance_count);
                    }
                }
            }
        }
        let pipelines = [
            &self.face3d_occluder_pipeline,
            &self.block_face3d_occluder_pipeline,
        ];
        self.draw_faces(&mut pass, pipelines, |see_through| {
            hidden_line || !see_through
        });
    }

    /// The 3-D faces that `take` picks, by whether they show what is behind them,
    /// with a pipeline for the loose ones and another for those of blocks.
    fn draw_faces(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        [loose, in_blocks]: [&wgpu::RenderPipeline; 2],
        take: impl Fn(bool) -> bool,
    ) {
        let Some(fill) = &self.gpu_face3d_fill else {
            return;
        };
        let take = |see_through: bool| take(see_through && self.transparency_shown);
        pass.set_pipeline(loose);
        for chunk in fill.chunks_3d.iter().filter(|chunk| take(chunk.see_through)) {
            pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
            pass.draw(0..chunk.vertex_count, 0..1);
        }
        pass.set_pipeline(in_blocks);
        let chunks = fill.block_chunks_3d.iter();
        draw_block_face3d_chunks(pass, chunks.filter(|chunk| take(chunk.see_through)));
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        raster: Rectangle,
        surface_dest: Rectangle<u32>,
        surface_clip: Rectangle<u32>,
        bg_color: [f32; 4],
        mesh_wireframe: bool,
        hidden_line: bool,
        show_3d_edges: bool,
    ) {
        let msaa = &self.msaa_view;
        let [r, g, b, a] = bg_color;
        let clear_color = if self.clip_boundary.is_some() || self.skip_background {
            wgpu::Color::TRANSPARENT
        } else {
            wgpu::Color {
                r: r as f64,
                g: g as f64,
                b: b as f64,
                a: a as f64,
            }
        };
        // Non-rectangular viewport clip: the boundary is stamped into the
        // just-cleared (0x00) stencil with `Invert`, so an odd (interior)
        // coverage becomes 0xFF. Every content pass then draws with reference
        // 0xFF so only the interior survives. Rectangular / unclipped viewports
        // leave the stencil at 0 and draw with reference 0 (the viewport's own
        // render rectangle does the clipping).
        let stencil_ref: u32 = if self.clip_boundary.is_some() {
            0xFF
        } else {
            0
        };

        // Render shadows only when a full target was allocated.
        if let Some(shadow_target) = self
            .shadow_full
            .as_ref()
            .map(|(_, view)| view)
            .filter(|_| self.shadow_enabled && !self.skip_geometry && !mesh_wireframe)
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow.render_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: shadow_target,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.shadow_uniform_bind_group, &[]);
            for (_, chunk) in self.active_mesh_chunks_indexed() {
                pass.set_pipeline(if chunk.compact_vertices {
                    &self.shadow_plain_pipeline
                } else {
                    &self.shadow_pipeline
                });
                pass.set_bind_group(
                    1,
                    chunk
                        .material_bind_group
                        .as_ref()
                        .unwrap_or(&self.mesh_default_material_bind_group),
                    &[],
                );
                pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
                pass.set_vertex_buffer(1, chunk.instance_buffer.slice(..));
                if chunk.index_count != 0 {
                    pass.set_index_buffer(chunk.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..chunk.index_count, 0, 0..chunk.instance_count);
                }
                if chunk.transp_index_count != 0 {
                    pass.set_index_buffer(
                        chunk.transp_index_buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    pass.draw_indexed(0..chunk.transp_index_count, 0, 0..chunk.instance_count);
                }
            }
        }

        // Scene-render cache: when `prepare` found this frame pixel-identical
        // to the last (unchanged view / geometry / selection / preview), the
        // resolve texture already holds the image. Skip every geometry pass +
        // the MSAA resolve and fall straight through to the blit below. This
        // is what makes a pure cursor move cost one fullscreen blit instead of
        // re-rasterizing the whole drawing every frame.
        if !self.skip_geometry {
            self.draw_mesh_depth(encoder, raster, mesh_wireframe, hidden_line);
            // ── Pass 1: hatch fills ────────────────────────────────────────────
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("hatch.render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            // Clear MSAA to background color on the first pass.
                            load: wgpu::LoadOp::Clear(clear_color),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        // Clip stencil starts at 0 (= "unclipped", passes content
                        // bound to reference 0); clip masks stamp 1 into interiors.
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                // Stamp the viewport clip boundary into the just-cleared stencil
                // (interior → 1) before any content draws, so every pass below can
                // clip to the shape with reference 1.
                if let Some((vbuf, vcount)) = &self.clip_boundary {
                    pass.set_pipeline(&self.clip_mask_pipeline);
                    pass.set_vertex_buffer(0, vbuf.slice(..));
                    pass.draw(0..*vcount, 0..1);
                }
                // The background shader returns an opaque colour whatever alpha it
                // is handed, so a see-through viewport cannot be asked for as a
                // transparent background — the pass has to not run.
                if !self.skip_background {
                    pass.set_pipeline(&self.background_pipeline);
                    pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                    pass.set_stencil_reference(stencil_ref);
                    pass.draw(0..3, 0..1);
                }
                self.gpu_live_map.draw(&mut pass, &self.live_map_pipeline, stencil_ref);
                // The capability-selected façade dispatches storage or texture
                // draws before wires so outlines remain on top in either backend.
                // Skipped while navigating because per-pixel hatch work dominates
                // hatch-heavy drawings.
                if !self.skip_hatch_frame {
                    self.hatch_gpu
                        .draw(&mut pass, &self.uniform_bind_group, stencil_ref);
                }
            }

            // ── Pass 2: raster images ─────────────────────────────────────────
            if !self.gpu_images.is_empty() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("image.render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                pass.set_pipeline(&self.image_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_stencil_reference(stencil_ref);
                for img in self.gpu_images.iter() {
                    pass.set_bind_group(1, &img.bind_group, &[]);
                    pass.set_vertex_buffer(0, img.vertex_buffer.slice(..));
                    pass.set_vertex_buffer(1, img.instance_buffer.slice(..));
                    pass.draw(0..img.vertex_count, 0..img.instance_count);
                }
            }

            // ── Pass 3: point clouds ──────────────────────────────────────────
            if !self.gpu_point_clouds.is_empty() {
                self.draw_point_clouds(encoder, raster, stencil_ref, wgpu::LoadOp::Load);
            }

            // ── Pass 4: solid meshes (batched) and the 3-D faces ──────────────
            // The faces hide the edges of the solids, and the see-through ones of
            // both blend over what is opaque of both.
            let faces = self.gpu_face3d_fill.as_ref();
            if !self.gpu_mesh_batch.is_empty()
                || !self.gpu_mesh_dynamic.is_empty()
                || faces.is_some_and(face3d_gpu::Face3DGpu::has_faces)
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mesh.render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_stencil_reference(stencil_ref);
                // Four draw paths share this pass:
                //  - Solid:           `mesh_pipeline` + triangle index buf.
                //  - Wireframe:       `mesh_wireframe_pipeline` + the
                //                     pre-built expanded wire vertex buffer.
                //  - HiddenLine:      depth prepass (`mesh_depth_pipeline` and
                //                     `face3d_depth_pipeline`, write Z, no
                //                     colour) → wire overlay.
                //  - Solid+Edges:     `mesh_pipeline` shaded fill → wire
                //                     overlay; LessEqual depth test on the
                //                     wire pass keeps the edges crisp on
                //                     top of the shaded surface.
                let want_solid_with_edges = !hidden_line && !mesh_wireframe && show_3d_edges;
                // Each path now binds a chunk's buffers and draws the whole chunk in
                // one call — a handful of draws total instead of one per solid.
                if hidden_line {
                    // Depth-only prepass: every solid surface occludes hidden edges,
                    // so both the opaque and the transparent tris write depth here.
                    for (_, c) in self.shown_mesh_chunks_indexed() {
                        pass.set_pipeline(if c.compact_vertices {
                            &self.mesh_plain_depth_pipeline
                        } else {
                            &self.mesh_depth_pipeline
                        });
                        pass.set_bind_group(
                            1,
                            c.material_bind_group
                                .as_ref()
                                .unwrap_or(&self.mesh_default_material_bind_group),
                            &[],
                        );
                        pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
                        pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
                        if c.index_count != 0 {
                            pass.set_index_buffer(
                                c.index_buffer.slice(..),
                                wgpu::IndexFormat::Uint32,
                            );
                            pass.draw_indexed(0..c.index_count, 0, 0..c.instance_count);
                        }
                        if c.transp_index_count != 0 {
                            pass.set_index_buffer(
                                c.transp_index_buffer.slice(..),
                                wgpu::IndexFormat::Uint32,
                            );
                            pass.draw_indexed(0..c.transp_index_count, 0, 0..c.instance_count);
                        }
                    }
                    // The 3-D faces hide the edges behind them as well.
                    let pipelines =
                        [&self.face3d_depth_pipeline, &self.block_face3d_depth_pipeline];
                    self.draw_faces(&mut pass, pipelines, |_| true);
                    pass.set_pipeline(&self.mesh_wireframe_pipeline);
                    pass.set_bind_group(1, &self.mesh_default_material_bind_group, &[]);
                    for (_, c) in self.shown_mesh_chunks_indexed() {
                        pass.set_bind_group(
                            1,
                            c.material_bind_group
                                .as_ref()
                                .unwrap_or(&self.mesh_default_material_bind_group),
                            &[],
                        );
                        pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
                        // Plain-mesh triangulation edges.
                        if c.wire_vertex_count != 0 {
                            pass.set_vertex_buffer(0, c.wire_vertex_buffer.slice(..));
                            pass.draw(0..c.wire_vertex_count, 0..c.instance_count);
                        }
                        // ACIS solid B-rep feature edges (LineList, non-indexed).
                        if c.painted_edge_count() != 0 {
                            pass.set_vertex_buffer(0, c.edge_vertex_buffer.slice(..));
                            pass.draw(0..c.painted_edge_count(), 0..c.instance_count);
                        }
                    }
                    // Silhouettes take the edge colour, like the edges above;
                    // black vanished on a dark background.
                    pass.set_pipeline(&self.silhouette_pipeline);
                    for chunk in &self.silhouette_chunks {
                        pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
                        pass.set_vertex_buffer(1, chunk.instance_buffer.slice(..));
                        pass.draw(chunk.vertices.clone(), 0..chunk.instance_count);
                    }
                    // Occluded edges: the same edges again, dashed, where
                    // a face or a visible edge is nearer.
                    if self.occluded_edges {
                        pass.set_pipeline(&self.mesh_occluded_pipeline);
                        for (_, c) in self.shown_mesh_chunks_indexed() {
                            pass.set_bind_group(
                                1,
                                c.material_bind_group
                                    .as_ref()
                                    .unwrap_or(&self.mesh_default_material_bind_group),
                                &[],
                            );
                            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
                            if c.wire_vertex_count != 0 {
                                pass.set_vertex_buffer(0, c.wire_vertex_buffer.slice(..));
                                pass.draw(0..c.wire_vertex_count, 0..c.instance_count);
                            }
                            if c.painted_edge_count() != 0 {
                                pass.set_vertex_buffer(0, c.edge_vertex_buffer.slice(..));
                                pass.draw(0..c.painted_edge_count(), 0..c.instance_count);
                            }
                        }
                    }
                } else {
                    if mesh_wireframe {
                        pass.set_pipeline(&self.mesh_wireframe_pipeline);
                        pass.set_bind_group(1, &self.mesh_default_material_bind_group, &[]);
                        for (_, c) in self.shown_mesh_chunks_indexed() {
                            pass.set_bind_group(
                                1,
                                c.material_bind_group
                                    .as_ref()
                                    .unwrap_or(&self.mesh_default_material_bind_group),
                                &[],
                            );
                            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
                            if c.wire_vertex_count != 0 {
                                pass.set_vertex_buffer(0, c.wire_vertex_buffer.slice(..));
                                pass.draw(0..c.wire_vertex_count, 0..c.instance_count);
                            }
                            if c.edge_vertex_count != 0 {
                                pass.set_vertex_buffer(0, c.edge_vertex_buffer.slice(..));
                                pass.draw(0..c.edge_vertex_count, 0..c.instance_count);
                            }
                        }
                        pass.set_pipeline(&self.silhouette_pipeline);
                        for chunk in &self.silhouette_chunks {
                            pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
                            pass.set_vertex_buffer(1, chunk.instance_buffer.slice(..));
                            pass.draw(chunk.vertices.clone(), 0..chunk.instance_count);
                        }
                    } else {
                        // Opaque fills first (they write depth), each LOD
                        // chunk at the levels `select_mesh_lods` chose.
                        for (index, c) in self.shown_mesh_chunks_indexed() {
                            pass.set_pipeline(if c.compact_vertices {
                                &self.mesh_plain_pipeline
                            } else {
                                &self.mesh_pipeline
                            });
                            pass.set_bind_group(
                                1,
                                c.material_bind_group
                                    .as_ref()
                                    .unwrap_or(&self.mesh_default_material_bind_group),
                                &[],
                            );
                            if c.index_count == 0 {
                                continue;
                            }
                            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
                            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
                            let Some(draws) = self.mesh_lod_draws.get(&index) else {
                                pass.set_index_buffer(
                                    c.index_buffer.slice(..),
                                    wgpu::IndexFormat::Uint32,
                                );
                                pass.draw_indexed(0..c.index_count, 0, 0..c.instance_count);
                                continue;
                            };
                            let mut bound = None;
                            for &(level, start, count) in draws {
                                if bound != Some(level) {
                                    let buffer = match level {
                                        0 => &c.index_buffer,
                                        level => &c.lod_index_buffers[level as usize - 1],
                                    };
                                    pass.set_index_buffer(
                                        buffer.slice(..),
                                        wgpu::IndexFormat::Uint32,
                                    );
                                    bound = Some(level);
                                }
                                pass.draw_indexed(
                                    start..start + count,
                                    0,
                                    0..c.instance_count,
                                );
                            }
                        }
                        let pipelines = [&self.face3d_pipeline, &self.block_face3d_pipeline];
                        self.draw_faces(&mut pass, pipelines, |see_through| !see_through);
                        // Transparent fills last, with depth writes disabled, so they
                        // blend over the opaque geometry behind them instead of
                        // culling it via the depth buffer.
                        for (_, c) in self.shown_mesh_chunks_indexed() {
                            pass.set_pipeline(if c.compact_vertices {
                                &self.mesh_plain_transparent_pipeline
                            } else {
                                &self.mesh_transparent_pipeline
                            });
                            pass.set_bind_group(
                                1,
                                c.material_bind_group
                                    .as_ref()
                                    .unwrap_or(&self.mesh_default_material_bind_group),
                                &[],
                            );
                            if c.transp_index_count == 0 {
                                continue;
                            }
                            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
                            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
                            pass.set_index_buffer(
                                c.transp_index_buffer.slice(..),
                                wgpu::IndexFormat::Uint32,
                            );
                            pass.draw_indexed(0..c.transp_index_count, 0, 0..c.instance_count);
                        }
                        let pipelines = [
                            &self.face3d_see_through_pipeline,
                            &self.block_face3d_see_through_pipeline,
                        ];
                        self.draw_faces(&mut pass, pipelines, |see_through| see_through);
                    }
                    // *WithEdges variants: overlay edge segments on top of the shaded
                    // fill in black (mesh_edge_black_pipeline). The LessEqual depth
                    // test keeps the edges visible over the fragments the fill wrote.
                    if want_solid_with_edges {
                        pass.set_pipeline(&self.mesh_edge_black_pipeline);
                        for (_, c) in self.shown_mesh_chunks_indexed() {
                            pass.set_bind_group(
                                1,
                                c.material_bind_group
                                    .as_ref()
                                    .unwrap_or(&self.mesh_default_material_bind_group),
                                &[],
                            );
                            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
                            if c.wire_vertex_count != 0 {
                                pass.set_vertex_buffer(0, c.wire_vertex_buffer.slice(..));
                                pass.draw(0..c.wire_vertex_count, 0..c.instance_count);
                            }
                            if c.painted_edge_count() != 0 {
                                pass.set_vertex_buffer(0, c.edge_vertex_buffer.slice(..));
                                pass.draw(0..c.painted_edge_count(), 0..c.instance_count);
                            }
                        }
                        pass.set_pipeline(&self.silhouette_black_pipeline);
                        for chunk in &self.silhouette_chunks {
                            pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
                            pass.set_vertex_buffer(1, chunk.instance_buffer.slice(..));
                            pass.draw(chunk.vertices.clone(), 0..chunk.instance_count);
                        }
                    }
                }
            }

            // ── Pass 5a: 2D fills ─────────────────────────────────────────────
            // Text greek, MultiLeader backgrounds: always drawn with colour.
            if let Some(ref fill) = self.gpu_face3d_fill {
                if !fill.chunks_2d.is_empty() || !fill.block_chunks_2d.is_empty() {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("face3d.render_pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: msaa,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &self.depth_view,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            }),
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                    pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                    pass.set_stencil_reference(stencil_ref);
                    if !fill.chunks_2d.is_empty() {
                        pass.set_pipeline(&self.face3d_pipeline);
                        for c in &fill.chunks_2d {
                            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
                            pass.draw(0..c.vertex_count, 0..1);
                        }
                    }
                    if !fill.block_chunks_2d.is_empty() {
                        pass.set_pipeline(&self.block_face3d_pipeline);
                        draw_block_face3d_chunks(&mut pass, fill.block_chunks_2d.iter());
                    }
                }
            }

            // In a filled-with-edges mode the mesh outline edges frame the shaded
            // fill and should read black; wireframe / hidden-line keep the entity
            // colour.
            let black_mesh_edges = !hidden_line && !mesh_wireframe && show_3d_edges;

            // ── Pass 5b: 3DFACE edges (batched, possibly multiple chunks) ────
            // FlatShaded / GouraudShaded hide the 3DFACE outline (the user
            // chose a clean shaded look); every other mode keeps it.
            if show_3d_edges && !self.gpu_face3d_edges.is_empty() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("face3d_edges.render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                pass.set_pipeline(&self.wire_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_stencil_reference(stencil_ref);
                self.draw_face3d_edges(&mut pass);
            }

            // ── Pass 5: wires ─────────────────────────────────────────────────
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("wire.render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_stencil_reference(stencil_ref);
                self.draw_lines(&mut pass, false, show_3d_edges, black_mesh_edges);
            }

            // ── Pass 5c: text, see-through lines and hatches ──────────────────
            // What blends is drawn after what lies under it: first the text
            // below the highest see-through line or fill, then those, then the
            // text above them. Text comes over the solid lines. What lies in
            // front of something still wins the depth test.
            // Selection / rollover text is drawn later with the selected-wire xray
            // overlay, after wipeouts, so normal text cannot hide its own tint.
            let see_through_lines = self.see_through.top_line() > NOTHING_SEE_THROUGH;
            let see_through_hatches =
                !self.skip_hatch_frame && self.hatch_translucent_gpu.draws_anything();
            let see_through = see_through_lines || see_through_hatches;
            if see_through || self.has_text() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("text.render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_stencil_reference(stencil_ref);
                // The text below a fill comes before it, also while the fills
                // are left out of a moving view: the other pass leaves it out.
                if self.see_through.top_line().max(self.see_through.hatches) > NOTHING_SEE_THROUGH {
                    self.draw_text(
                        &mut pass,
                        &self.text_under_pipeline,
                        &self.block_text_under_pipeline,
                    );
                }
                if see_through_lines {
                    if show_3d_edges {
                        pass.set_pipeline(&self.wire_see_through_pipeline);
                        self.draw_face3d_edges(&mut pass);
                    }
                    self.draw_lines(&mut pass, true, show_3d_edges, black_mesh_edges);
                }
                if see_through_hatches {
                    self.hatch_translucent_gpu.draw(
                        &mut pass,
                        &self.uniform_bind_group,
                        stencil_ref,
                    );
                }
                self.draw_text(&mut pass, &self.text_pipeline, &self.block_text_pipeline);
            }

            // ── Pass 6: wipeout fills (drawn after wires to mask them) ────────
            if !self.gpu_wipeouts.is_empty() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("wipeout.render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                pass.set_pipeline(&self.wipeout_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_stencil_reference(stencil_ref);
                for (i, wipeout) in self.gpu_wipeouts.iter().enumerate() {
                    if self.wipeout_skip_flags.get(i).copied().unwrap_or(false) {
                        continue;
                    }
                    pass.set_bind_group(1, &wipeout.bind_group, &wipeout.dynamic_offsets);
                    pass.set_vertex_buffer(0, wipeout.vertex_buffer.slice(..));
                    pass.set_vertex_buffer(1, wipeout.instance_buffer.slice(..));
                    pass.draw(0..6, 0..wipeout.instance_count);
                }
            }

            // ── Pass 6b: live command/grip preview overlay ────────────────────
            // Wipeouts intentionally mask resident drawing geometry, but they must
            // never mask temporary construction geometry belonging to an active
            // command or grip edit. Draw those previews after the wipeout pass.
            //
            // The xray variants keep previews independent of resident depth while
            // the shared content stencil still respects viewport/XCLIP clipping.
            let have_preview_overlay = self
                .gpu_preview_wires
                .iter()
                .any(|wire| wire.instance_count > 0)
                || self
                    .gpu_preview_block_wires
                    .iter()
                    .any(|wire| wire.instance_count > 0)
                || self
                    .gpu_preview_circles
                    .iter()
                    .any(|circle| circle.instance_count > 0)
                || self
                    .gpu_preview_ellipses
                    .iter()
                    .any(|ellipse| ellipse.instance_count > 0)
                || !self.text_preview_gpu.is_empty();

            if have_preview_overlay && !self.preview_overlay_direct {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("preview_overlay.render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_stencil_reference(stencil_ref);

                if self
                    .gpu_preview_wires
                    .iter()
                    .any(|wire| wire.instance_count > 0)
                {
                    pass.set_pipeline(&self.wire_xray_pipeline);
                    for wire in &self.gpu_preview_wires {
                        if wire.instance_count == 0 {
                            continue;
                        }
                        if let Some(bg) = &wire.const_bind_group {
                            pass.set_bind_group(1, bg.as_ref(), &[]);
                        }
                        pass.set_vertex_buffer(0, wire.instance_buffer.slice(..));
                        pass.draw(
                            0..6,
                            wire.first_instance..wire.first_instance + wire.instance_count,
                        );
                    }
                }

                if self
                    .gpu_preview_block_wires
                    .iter()
                    .any(|wire| wire.instance_count > 0)
                {
                    pass.set_pipeline(&self.block_wire_xray_pipeline);
                    for wire in &self.gpu_preview_block_wires {
                        if wire.instance_count > 0 {
                            bind_and_draw_block_wire(&mut pass, wire);
                        }
                    }
                }

                if self
                    .gpu_preview_circles
                    .iter()
                    .any(|circle| circle.instance_count > 0)
                {
                    pass.set_pipeline(&self.circle_xray_pipeline);
                    for circle in &self.gpu_preview_circles {
                        if circle.instance_count > 0 {
                            pass.set_vertex_buffer(0, circle.instance_buffer.slice(..));
                            pass.draw(0..6, 0..circle.instance_count);
                        }
                    }
                }

                if self
                    .gpu_preview_ellipses
                    .iter()
                    .any(|ellipse| ellipse.instance_count > 0)
                {
                    pass.set_pipeline(&self.ellipse_xray_pipeline);
                    for ellipse in &self.gpu_preview_ellipses {
                        if ellipse.instance_count > 0 {
                            pass.set_vertex_buffer(0, ellipse.instance_buffer.slice(..));
                            pass.draw(0..6, 0..ellipse.instance_count);
                        }
                    }
                }

                if let Some(atlas) = &self.text_atlas_gpu {
                    if !self.text_preview_gpu.is_empty() {
                        // Same glyph shader as ordinary text, but depth-independent:
                        // previews are temporary UI geometry, not resident drawing.
                        pass.set_pipeline(&self.text_highlight_pipeline);
                        pass.set_bind_group(1, &atlas.bind_group, &[]);
                        for text in &self.text_preview_gpu {
                            text.draw(&mut pass);
                        }
                    }
                }
            }

            if self.wire_highlight_target.is_none() && self.has_wire_highlights() {
                self.render_wire_highlights(
                    encoder,
                    raster,
                    stencil_ref,
                    hidden_line || !mesh_wireframe,
                    None,
                    (true, true),
                );
            }

            // ── Pass 7: the points alone ──────────────────────────────────────
            // All that was drawn leaves its depth and none of its colour, so
            // only the points in sight are left.
            if self.points_alone {
                let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
                self.draw_point_clouds(encoder, raster, stencil_ref, clear);
            }

            // ── Resolve MSAA → resolve texture ────────────────────────────────
            // Both are the same (rounded `alloc_size`) offscreen texture, so the
            // resolve never touches the surface. Only the drawn [0, render_size]
            // corner holds content; the rounded border stays the cleared bg color
            // and is never sampled (the blit UV is scaled to render/alloc).
            if msaa_samples() > 1 {
                let _resolve = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("msaa.resolve_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa,
                        depth_slice: None,
                        resolve_target: Some(&self.resolve_view),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Discard,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                // No draw calls — the pass itself triggers the MSAA resolve.
            }
        } // end `if !self.skip_geometry`

        // A halo keeps clear of what its own mask covers. A line in front of
        // a solid lies inside the solid's, so the solids have a mask apart.
        let split = self.wire_highlight_solids.is_some();
        let overlays = [
            (self.wire_highlight_solids.as_ref(), (true, false)),
            (self.wire_highlight_target.as_ref(), (!split, true)),
        ]
        .into_iter()
        .filter_map(|(targets, drawn)| Some((targets?, drawn)))
        .filter(|_| self.has_wire_highlights());
        // After the base resolve, the MSAA color target is available as scratch.
        // Keep the existing depth/stencil and resolve the highlight separately.
        for (targets, drawn) in overlays.clone().filter(|_| self.wire_highlight_dirty) {
            self.render_wire_highlights(
                encoder,
                raster,
                stencil_ref,
                hidden_line || !mesh_wireframe,
                Some(&targets.mask),
                drawn,
            );
            if !targets.glow {
                continue;
            }
            let passes = [
                ("halo_tiles.render_pass", &targets.tiles, &self.halo_tiles_pipeline, &targets.mask_input),
                ("halo_rows.render_pass", &targets.rows, &self.halo_rows_pipeline, &targets.tile_input),
                ("halo_bake.render_pass", &targets.halo, &self.halo_bake_pipeline, &targets.rows_input),
            ];
            for (label, view, pipeline, input) in passes {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(label),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, input, &[]);
                pass.draw(0..6, 0..1);
            }
        }

        // ── Blit resolve texture → surface target at surface_dest position ──
        // The viewport maps the NDC quad to exactly `surface_dest` in the
        // swap-chain; `uv_offset` + `uv_scale` (passed through the blit
        // uniform) crop the resolve so we sample only the visible portion
        // of the full viewport's MSAA texture.
        if surface_dest.width > 0 && surface_dest.height > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("blit.render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(
                surface_dest.x as f32,
                surface_dest.y as f32,
                surface_dest.width as f32,
                surface_dest.height as f32,
                0.0,
                1.0,
            );
            pass.set_pipeline(&self.blit_pipeline);
            pass.set_scissor_rect(
                surface_clip.x,
                surface_clip.y,
                surface_clip.width,
                surface_clip.height,
            );
            pass.set_bind_group(0, &self.blit_bind_group, &[]);
            pass.draw(0..6, 0..1);
            for (targets, _) in overlays {
                pass.set_pipeline(&self.glow_pipeline);
                pass.set_bind_group(0, &targets.glow_input, &[]);
                pass.draw(0..6, 0..1);
            }
        }

        // Simple line-command previews live above the cached base scene. The
        // resolve texture therefore stays clean, and moving an endpoint only
        // redraws these few instances plus the viewport blit.
        if self.preview_overlay_direct && surface_dest.width > 0 && surface_dest.height > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("preview_wire_overlay.render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(
                surface_dest.x as f32,
                surface_dest.y as f32,
                surface_dest.width as f32,
                surface_dest.height as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(
                surface_clip.x,
                surface_clip.y,
                surface_clip.width,
                surface_clip.height,
            );
            pass.set_pipeline(&self.wire_preview_overlay_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            for wire in &self.gpu_preview_wires {
                if wire.instance_count == 0 {
                    continue;
                }
                if let Some(bg) = &wire.const_bind_group {
                    pass.set_bind_group(1, bg.as_ref(), &[]);
                }
                pass.set_vertex_buffer(0, wire.instance_buffer.slice(..));
                pass.draw(
                    0..6,
                    wire.first_instance..wire.first_instance + wire.instance_count,
                );
            }
            if self
                .gpu_preview_block_wires
                .iter()
                .any(|wire| wire.instance_count > 0)
            {
                pass.set_pipeline(&self.block_wire_preview_overlay_pipeline);
                for wire in &self.gpu_preview_block_wires {
                    if wire.instance_count > 0 {
                        bind_and_draw_block_wire(&mut pass, wire);
                    }
                }
            }
            if self
                .gpu_preview_circles
                .iter()
                .any(|circle| circle.instance_count > 0)
            {
                pass.set_pipeline(&self.circle_preview_overlay_pipeline);
                for circle in &self.gpu_preview_circles {
                    if circle.instance_count > 0 {
                        pass.set_vertex_buffer(0, circle.instance_buffer.slice(..));
                        pass.draw(0..6, 0..circle.instance_count);
                    }
                }
            }
            if self
                .gpu_preview_ellipses
                .iter()
                .any(|ellipse| ellipse.instance_count > 0)
            {
                pass.set_pipeline(&self.ellipse_preview_overlay_pipeline);
                for ellipse in &self.gpu_preview_ellipses {
                    if ellipse.instance_count > 0 {
                        pass.set_vertex_buffer(0, ellipse.instance_buffer.slice(..));
                        pass.draw(0..6, 0..ellipse.instance_count);
                    }
                }
            }
            if let Some(atlas) = &self.text_atlas_gpu {
                if !self.text_preview_gpu.is_empty() {
                    pass.set_pipeline(&self.text_preview_overlay_pipeline);
                    pass.set_bind_group(1, &atlas.bind_group, &[]);
                    for text in &self.text_preview_gpu {
                        text.draw(&mut pass);
                    }
                }
            }
        }
    }

    /// Reset every cache key that describes this slot's uploaded content.
    pub fn forget_cached_keys(&mut self) {
        self.block_lod = Default::default();
        self.wire_highlight_target = None;
        self.wire_highlight_solids = None;
        self.wire_highlight_dirty = false;
        self.selected_highlight_gpu_cache = None;
        self.highlight_wire_cache.clear();
        self.highlight_wire_cache_bytes = 0;
        self.highlight_wire_chunks.clear();
        self.highlight_wire_chunk_bytes = 0;
        self.highlight_wire_cache_key = None;
        // The dense-highlight overlay const buffers mirror the arenas' consts;
        // an arena rebuild invalidates them (the length guards in
        // highlight_dense double-check).
        self.dense_highlight_consts.clear();
        self.cached_epoch = (u64::MAX, u64::MAX, u64::MAX);
        self.cached_wire_id = u64::MAX;
        self.cached_arena_id = u64::MAX;
        self.see_through.wires = [None; 2];
        self.overlay_id = u64::MAX;
        self.overlay_blocks = Default::default();
        self.analytic_key = u64::MAX;
        self.analytic_own = false;
        self.cached_selection = (u64::MAX, u64::MAX);
        self.cached_hover_generation = None;
        self.hover_text_gpu_cache = None;
        self.cached_highlight_key = (u64::MAX, u64::MAX);
        self.cached_mesh_content_id = u64::MAX;
        self.mesh_orders.clear();
        self.mesh_order_source = None;
        self.cached_face3d_key = (u64::MAX, false, false, u64::MAX);
        self.faces_among_wires = (u64::MAX, false);
        self.cached_solid_visibility = (u64::MAX, [u32::MAX; 3], u64::MAX);
        self.cached_hatch_source = None;
        self.cached_preview_hatch_source = None;
        self.cached_selection_hatch_source = None;
        self.cached_wipeout_source = None;
        self.cached_image_source = None;
        self.cached_point_cloud_source = None;
        self.cached_text_source = None;
        self.cached_block_text_key = (0, 0);
        self.cached_selected_annotation_source = None;
        self.cached_selected_extra = None;
        self.cached_mesh_source = None;
        self.cached_face3d_source = None;
        self.cached_face3d_depth_source = None;
        self.wire_cull_key = (u64::MAX, u64::MAX, 0, 0);
        self.wire_cull_view = None;
        self.hatch_lod_key = (usize::MAX, u64::MAX, 0, 0, false);
        self.wipeout_lod_key = (usize::MAX, u64::MAX, 0, 0, false);
        self.silhouette_key = NO_SILHOUETTE_KEY;
        self.silhouette_source_key = (usize::MAX, usize::MAX, u64::MAX);
        self.render_sig = u64::MAX;
        // The retained-upload record is part of the slot's cached state.
        self.partition_contributors = wire_arena::ContributorSet::default();
        self.analytic_slots = None;
        self.partition_depth_generation = u64::MAX;
    }

    /// Accept the errors seen so far without dropping this slot's caches.
    pub fn absorb_gpu_errors(&mut self, errors: usize) {
        self.gpu_error_epoch = errors;
    }

    /// Catch errors delivered after the previous upload/submit completed.
    pub fn sync_gpu_error_epoch(&mut self) {
        let errors = gpu_errors_seen();
        if errors == self.gpu_error_epoch {
            return;
        }
        self.gpu_error_epoch = errors;
        self.forget_cached_keys();
        self.wire_arena = None;
        self.wire_arena_mesh = None;
        self.wire_arena_id = u64::MAX;
        self.partition_contributors = wire_arena::ContributorSet::default();
        self.analytic_slots = None;
        self.partition_depth_generation = u64::MAX;
        self.alloc_size = Size::new(0, 0);
        self.shadow_full = None;
        self.background_source_id = usize::MAX;
        self.environment_source_id = usize::MAX;
    }

    /// Give this slot's device memory back and forget what it held.
    ///
    /// A slot nobody is drawing still owns its wire arena, its render targets,
    /// its text atlas and every category buffer — tens of megabytes each. Held
    /// while another viewport is asking for an allocation, that is the
    /// difference between a degraded frame and a session that cannot recover.
    ///
    /// Everything released here is derived state with a rebuild path guarded by
    /// a cache key, and every one of those keys is reset, so the next frame that
    /// needs this slot builds it again. The cost of releasing a slot that turns
    /// out to be needed is one slow frame.
    pub fn release_heavy_resources(&mut self, device: &wgpu::Device) {
        self.forget_cached_keys();

        self.points = Default::default();
        self.gpu_wires = std::sync::Arc::new(Vec::new());
        self.gpu_block_wires = std::sync::Arc::new(Vec::new());
        self.gpu_circles = std::sync::Arc::new(Vec::new());
        self.gpu_ellipses = std::sync::Arc::new(Vec::new());
        self.gpu_overlay_wires.clear();
        self.gpu_overlay_late.clear();
        self.plan_preview = None;
        self.drawing_plan = false;
        self.gpu_overlay_block_wires.clear();
        self.overlay_blocks = Default::default();
        self.gpu_overlay_circles.clear();
        self.gpu_overlay_ellipses.clear();
        self.overlay_shared.clear();
        self.wire_handle_index = std::sync::Arc::new(rustc_hash::FxHashMap::default());
        self.wire_arena = None;
        self.wire_arena_mesh = None;
        self.wire_arena_fallback = std::sync::Arc::new(Vec::new());
        self.wire_arena_fallback_kind = None;
        self.wire_arena_fallback_handles.clear();
        self.wire_arena_id = u64::MAX;
        self.partition_contributors = wire_arena::ContributorSet::default();
        self.analytic_slots = None;
        self.partition_depth_generation = u64::MAX;

        self.gpu_selected_wires.clear();
        self.gpu_selected_block_wires.clear();
        self.solid_edges = HighlightLines::default();
        self.gpu_selected_circles.clear();
        self.gpu_selected_ellipses.clear();
        self.gpu_preview_wires.clear();
        self.gpu_preview_block_wires.clear();
        self.gpu_preview_circles.clear();
        self.gpu_preview_ellipses.clear();
        self.gpu_halo_wires.clear();
        self.gpu_halo_circles.clear();
        self.gpu_halo_ellipses.clear();
        self.cached_halo_source = None;
        self.hatch_gpu.clear();
        self.hatch_translucent_gpu.clear();
        self.gpu_wipeouts = std::sync::Arc::default();
        self.wipeout_skip_flags.clear();
        self.gpu_images.clear();
        self.gpu_live_map = Default::default();
        self.gpu_point_clouds.clear();
        self.release_background_images(device);
        self.gpu_mesh_batch = Default::default();
        self.gpu_mesh_dynamic.clear();
        self.mesh_disabled_chunks.clear();
        self.mesh_dynamic_handles.clear();
        self.mesh_ranges_by_handle.clear();
        self.mesh_lod_levels.clear();
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
        self.mesh_highlight_draws.clear();
        // The 3D faces' fill, which holds the 2-D fills and the faces of
        // polyface and polygon meshes as well, and their edges.
        self.gpu_face3d_fill = None;
        self.gpu_face3d_edges.clear();
        self.see_through = Default::default();
        self.silhouette_chunks.clear();
        self.silhouette_source_groups = Default::default();
        self.silhouette_detail = Default::default();
        self.silhouette_job = None;
        self.clip_boundary = None;

        self.text_atlas_gpu = None;
        self.text_atlas_revision = 0;
        self.text_gpu.clear();
        self.block_text_gpu.clear();
        self.overlay_text_gpu.clear();
        self.overlay_block_text_gpu.clear();
        self.block_text_highlight_gpu.clear();
        self.text_highlight_gpu.clear();
        self.text_preview_gpu.clear();

        self.give_back_render_targets(device);
        self.targets_released = false;
    }

    /// Give back only what drawing a frame needs, and keep every upload with
    /// the key that describes it: the slot of a viewport the zoom or a pan left
    /// off the canvas of the layout on screen, which comes back with the next
    /// zoom or pan (see [`MultiPipeline::release_idle_slots`]).
    pub fn release_render_targets(&mut self, device: &wgpu::Device) {
        // The new resolve texture is empty: back at the very same placement,
        // the viewport must draw again, not blit it (its signature matches).
        self.render_sig = u64::MAX;
        self.block_lod = Default::default();
        if self.wire_borrowed {
            self.forget_arena_ranges();
        }
        self.give_back_render_targets(device);
        self.targets_released = true;
    }

    /// Forget the cull ranges and the levels of detail chosen for the last
    /// frame this slot drew: a level let go since is freed, and the next
    /// frame that draws the slot culls and chooses again. A slot that draws
    /// a whole upload, with no arena to cull, keeps it: it holds no level.
    pub(in crate::scene) fn forget_level_ranges(&mut self) {
        self.block_lod.forget_chosen();
        let culls_an_arena = self.wire_borrowed
            || (self.wire_arena_id != u64::MAX && self.wire_arena_id == self.cached_arena_id);
        if culls_an_arena {
            self.gpu_wires = std::sync::Arc::new(Vec::new());
            self.wire_cull_key = (u64::MAX, u64::MAX, 0, 0);
            self.wire_cull_view = None;
        }
    }

    /// Forget the draw and highlight ranges this slot holds over an arena it
    /// does not own: the arena of the slot it borrows from, or the one it has
    /// just handed over. Kept, they would keep that arena alive after its
    /// owner rebuilt it. The next frame that draws this viewport culls and
    /// tints them again, as a camera change and a new selection do.
    pub(in crate::scene) fn forget_arena_ranges(&mut self) {
        self.block_lod = Default::default();
        self.gpu_wires = std::sync::Arc::new(Vec::new());
        self.wire_arena_fallback = std::sync::Arc::new(Vec::new());
        self.wire_arena_fallback_kind = None;
        self.wire_arena_fallback_handles.clear();
        self.wire_cull_key = (u64::MAX, u64::MAX, 0, 0);
        self.wire_cull_view = None;
        // Selection and hover tinted through the arena (`highlight_dense`),
        // with the const buffers that mirror its consts.
        self.gpu_selected_wires.clear();
        self.solid_edges.wires.clear();
        self.selected_highlight_gpu_cache = None;
        self.dense_highlight_consts.clear();
        self.cached_selection = (u64::MAX, u64::MAX);
        self.cached_hover_generation = None;
    }

    /// The render, halo and shadow targets back to their smallest size.
    fn give_back_render_targets(&mut self, device: &wgpu::Device) {
        // `ensure_depth_texture` drops the halo targets only when the rounded
        // size changes.
        self.wire_highlight_target = None;
        self.wire_highlight_solids = None;
        // `shadow_enabled` is left alone, so `sync_shadow_target` reallocates
        // on the next frame that still wants shadows.
        if self.shadow_full.take().is_some() {
            self.rebuild_frame_bind_group(device);
        }
        // Back to the smallest allocation the rounding allows (128x128, about
        // 0.6 MiB against the ~70 MiB a full-canvas slot holds). Going through
        // `ensure_depth_texture` rather than reaching for the textures directly
        // keeps the blit bind group consistent with the views it samples.
        self.ensure_depth_texture(device, Size::new(1, 1));
        // ...and make the next real size a mismatch, so it reallocates.
        self.alloc_size = Size::new(0, 0);
    }

    pub fn ensure_depth_texture(&mut self, device: &wgpu::Device, size: Size<u32>) {
        // Record the requested render size every frame (the blit UV scale reads
        // it); only reallocate the textures when the *rounded* size changes.
        let max_dim = device.limits().max_texture_dimension_2d.max(1);
        MAX_SURFACE_SIDE.store(max_dim, std::sync::atomic::Ordering::Relaxed);
        let clamped = Size::new(size.width.clamp(1, max_dim), size.height.clamp(1, max_dim));
        self.depth_texture_size = clamped;
        let alloc = Size::new(
            round_up_tex(clamped.width, max_dim),
            round_up_tex(clamped.height, max_dim),
        );
        if self.alloc_size != alloc {
            let size = alloc;
            self.wire_highlight_target = None;
            self.wire_highlight_solids = None;
            let depth_tex = create_depth_texture(device, size);
            self.depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.mesh_depth_texture = create_mesh_depth_texture(device, size, self.mesh_depth_copy);
            self.mesh_depth_view = self
                .mesh_depth_texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            self.rebuild_frame_bind_group(device);
            let resolve_tex = create_resolve_texture(device, size, self.surface_format);
            let resolve_view = resolve_tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.msaa_view = if msaa_samples() > 1 {
                create_msaa_texture(device, size, self.surface_format)
                    .create_view(&wgpu::TextureViewDescriptor::default())
            } else {
                resolve_tex.create_view(&wgpu::TextureViewDescriptor::default())
            };
            self.blit_bind_group = self.resolve_blit_bind_group(device, &resolve_view, &self.blit_sampler);
            self.resolve_view = resolve_view;
            self.alloc_size = alloc;
        }
    }

    /// The size [`Self::ensure_depth_texture`] allocates for a `size` request.
    pub(in crate::scene) fn target_alloc_size(device: &wgpu::Device, size: Size<u32>) -> Size<u32> {
        let max_dim = device.limits().max_texture_dimension_2d.max(1);
        Size::new(
            round_up_tex(size.width.clamp(1, max_dim), max_dim),
            round_up_tex(size.height.clamp(1, max_dim), max_dim),
        )
    }

    /// Take over `donor`'s render targets, which have the size this slot is
    /// about to allocate, and give `donor` back the smallest ones. The
    /// resolve texture holds the donor's last frame, so this slot draws
    /// again instead of blitting it; the donor does too, should it draw again.
    fn adopt_render_targets(&mut self, donor: &mut Pipeline, device: &wgpu::Device) {
        std::mem::swap(&mut self.depth_view, &mut donor.depth_view);
        std::mem::swap(&mut self.mesh_depth_texture, &mut donor.mesh_depth_texture);
        std::mem::swap(&mut self.mesh_depth_view, &mut donor.mesh_depth_view);
        std::mem::swap(&mut self.msaa_view, &mut donor.msaa_view);
        std::mem::swap(&mut self.resolve_view, &mut donor.resolve_view);
        std::mem::swap(&mut self.alloc_size, &mut donor.alloc_size);
        self.wire_highlight_target = None;
        self.wire_highlight_solids = None;
        self.targets_released = false;
        self.render_sig = u64::MAX;
        self.rebuild_frame_bind_group(device);
        self.blit_bind_group = self.resolve_blit_bind_group(device, &self.resolve_view, &self.blit_sampler);
        // The donor's bind groups still name the views it handed over: point
        // them at what it holds now before it gives that back.
        donor.rebuild_frame_bind_group(device);
        donor.blit_bind_group = donor.resolve_blit_bind_group(device, &donor.resolve_view, &donor.blit_sampler);
        donor.release_render_targets(device);
    }

    pub(in crate::scene) fn prepare_wire_highlight_overlay(
        &mut self,
        device: &wgpu::Device,
        separate: bool,
        dirty: bool,
    ) {
        let glow = self.halo_glow.load(std::sync::atomic::Ordering::Relaxed);
        // Switching effects changes both the mask (solid faces) and which
        // intermediate textures are needed, even with an unchanged selection.
        if self.wire_highlight_target.as_ref().is_some_and(|t| t.glow != glow) {
            self.wire_highlight_target = None;
            self.wire_highlight_solids = None;
        }
        self.wire_highlight_dirty = separate && dirty;
        if !separate {
            self.wire_highlight_target = None;
            self.wire_highlight_solids = None;
        } else {
            if self.wire_highlight_target.is_none() && self.has_wire_highlights() {
                self.wire_highlight_target = Some(self.halo_targets(device, glow));
                self.wire_highlight_dirty = true;
            }
            let split = glow && self.has_solid_highlights() && self.has_line_highlights();
            if split != self.wire_highlight_solids.is_some() {
                self.wire_highlight_solids = split.then(|| self.halo_targets(device, glow));
                self.wire_highlight_dirty = true;
            }
        }
    }

    fn halo_targets(&self, device: &wgpu::Device, glow: bool) -> HaloTargets {
        let view = |size, format| {
            create_resolve_texture(device, size, format)
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let mask = view(self.alloc_size, self.surface_format);
        // Recolouring reads only the mask. Keep a valid binding for
        // the composite without allocating full-size halo textures.
        let size = if glow { self.alloc_size } else { Size::new(1, 1) };
        let tiles = view(Size::new(size.width.div_ceil(16), size.height.div_ceil(16)), HALO_FORMAT);
        let rows = view(size, HALO_FORMAT);
        let halo = view(size, HALO_FORMAT);
        HaloTargets {
            glow,
            mask_input: self.resolve_blit_bind_group(device, &mask, &self.halo_sampler),
            tile_input: self.glow_bind_group(device, &mask, &tiles),
            rows_input: self.glow_bind_group(device, &rows, &tiles),
            tiles,
            glow_input: self.glow_bind_group(device, &halo, &mask),
            mask,
            rows,
            halo,
        }
    }

    fn glow_bind_group(
        &self,
        device: &wgpu::Device,
        halo: &wgpu::TextureView,
        mask: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glow.bind_group"),
            layout: &self.glow_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(halo),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.halo_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.blit_uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(mask),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.resolve_view),
                },
            ],
        })
    }

    fn resolve_blit_bind_group(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit.bind_group"),
            layout: &self.blit_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.blit_uniform_buffer.as_entire_binding(),
                },
            ],
        })
    }
}

/// Round a texture dimension up to a coarse grid so a live divider drag
/// doesn't recreate the depth / MSAA / resolve textures on every frame. See
/// `alloc_size` — this is the mitigation for the Windows-Firefox freeze (#191).
fn round_up_tex(n: u32, max_dim: u32) -> u32 {
    const GRID: u32 = 128;
    n.max(1)
        .div_ceil(GRID)
        .saturating_mul(GRID)
        .min(max_dim.max(1))
}

/// `true` when the world-XY AABB projects entirely outside the
/// viewport rect (extended by [`OFFSCREEN_MARGIN_FRAC`] to absorb pan inertia
/// and avoid edge pop-in). Phase 2.2 mesh-frustum / Phase 2.3 hatch +
/// wipeout cull. Equivalent to a 2D bounding-box rejection test in
/// NDC; uses the same 4-corner projection that LOD picking already
/// does, so the extra cost is negligible. Geometry with a known depth
/// extent calls [`box_offscreen`] instead.
///
/// IMPORTANT: the AABB must be in the same local space (world_offset
/// subtracted) that `view_proj` expects. `WipeoutGpu.world_aabb` rebuilds
/// the absolute local-space rect from `model.world_origin + boundary
/// extents` for this reason; meshes already store an absolute rect.
fn aabb_offscreen(
    aabb: [f64; 4],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> bool {
    let [x0, y0, x1, y1] = aabb;
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return false;
    }
    let w = clip_w as f32;
    let h = clip_h as f32;
    // A corner behind the perspective eye mirrors across the screen, so the
    // projected union bounds nothing: never cull in that case (#64). Without a
    // depth extent there is no telling where this geometry really sits, so a
    // box entirely behind the eye is kept too.
    let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| {
        crate::scene::view::projection::project_ndc(view_rot, eye, glam::DVec3::new(x, y, 0.0))
    });
    let mut min_px = f32::INFINITY;
    let mut max_px = f32::NEG_INFINITY;
    let mut min_py = f32::INFINITY;
    let mut max_py = f32::NEG_INFINITY;
    for c in &corners {
        let Some(c) = c else { return false };
        let px = (c.x + 1.0) * 0.5 * w;
        let py = (1.0 - c.y) * 0.5 * h;
        if px < min_px {
            min_px = px;
        }
        if px > max_px {
            max_px = px;
        }
        if py < min_py {
            min_py = py;
        }
        if py > max_py {
            max_py = py;
        }
    }
    let mx = w * OFFSCREEN_MARGIN_FRAC;
    let my = h * OFFSCREEN_MARGIN_FRAC;
    max_px < -mx || min_px > w + mx || max_py < -my || min_py > h + my
}

/// 25% pad on each side — matches `view_world_aabb` (wire path), keeps edge
/// geometry rendered while panning before the next upload reaches the GPU.
const OFFSCREEN_MARGIN_FRAC: f32 = 0.25;

/// The view a hatch visibility pass ([`Pipeline::compute_hatch_lod`]) was
/// worked out for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HatchLodView {
    pub view_rot: glam::Mat4,
    pub eye: glam::DVec3,
    pub clip: [u32; 2],
    /// [`hatch_gpu::HatchGpu::resident_generation`] of the opaque and the
    /// translucent fills.
    pub fills: [u64; 2],
}

impl HatchLodView {
    /// Whether the visibility worked out for `self` still holds for `now`.
    ///
    /// In a parallel view a pan moves every fill across the screen by the
    /// same amount and changes no fill's size, so the sub-pixel test gives
    /// the same answers. The offscreen test keeps a margin of
    /// [`OFFSCREEN_MARGIN_FRAC`] of the view on each side, so nothing it
    /// culled can reach the screen before the pan has moved past that margin.
    /// A fill it kept may leave the screen; drawing it costs only the clipped
    /// triangles. Anything else (a zoom, an orbit, a resize, new fills, a
    /// perspective view) works it out again.
    pub(crate) fn still_holds(&self, now: &HatchLodView) -> bool {
        if self.fills != now.fills || self.clip != now.clip || self.view_rot != now.view_rot {
            return false;
        }
        // Only a parallel projection keeps every size through a pan.
        if self.view_rot.row(3) != glam::Vec4::W {
            return false;
        }
        let moved = self.view_rot * (now.eye - self.eye).as_vec3().extend(0.0);
        let [w, h] = self.clip.map(|side| side as f32);
        (moved.x * 0.5 * w).abs() <= w * OFFSCREEN_MARGIN_FRAC
            && (moved.y * 0.5 * h).abs() <= h * OFFSCREEN_MARGIN_FRAC
    }
}

/// [`aabb_offscreen`] for a box that has a real depth extent. A tilted or
/// perspective view maps the far face to a different screen rect than the near
/// one, so the test needs all eight corners: projecting the footprint alone
/// would cull geometry that the camera can still see. `depth_ignored` is the
/// caller's [`parallel_view_ignores_depth`] answer, passed in so it is decided
/// once per view rather than once per box.
fn box_offscreen(
    bounds: [f64; 6],
    depth_ignored: bool,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> bool {
    match box_footprint(bounds, depth_ignored, view_rot, eye, clip_w, clip_h) {
        BoxFootprint::Unbounded => false,
        BoxFootprint::Behind => true,
        BoxFootprint::Rect([min_px, min_py, max_px, max_py]) => {
            let (mx, my) = offscreen_margins(clip_w, clip_h);
            max_px < -mx || min_px > clip_w as f32 + mx || max_py < -my || min_py > clip_h as f32 + my
        }
    }
}

/// Whether the whole box lands inside the margin [`box_offscreen`] keeps, so
/// that every box inside it is on screen too: the projection of a box in
/// front of the eye stays inside the projection of any box holding it.
fn box_onscreen(
    bounds: [f64; 6],
    depth_ignored: bool,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> bool {
    match box_footprint(bounds, depth_ignored, view_rot, eye, clip_w, clip_h) {
        BoxFootprint::Rect([min_px, min_py, max_px, max_py]) => {
            let (mx, my) = offscreen_margins(clip_w, clip_h);
            min_px >= -mx && max_px <= clip_w as f32 + mx && min_py >= -my && max_py <= clip_h as f32 + my
        }
        BoxFootprint::Unbounded | BoxFootprint::Behind => false,
    }
}

fn offscreen_margins(clip_w: u32, clip_h: u32) -> (f32, f32) {
    (clip_w as f32 * OFFSCREEN_MARGIN_FRAC, clip_h as f32 * OFFSCREEN_MARGIN_FRAC)
}

/// Where a world box lands on screen.
enum BoxFootprint {
    /// Not bounded on screen: non-finite bounds, or a box straddling the eye
    /// plane, whose projected corners bound nothing.
    Unbounded,
    /// Every corner is behind the eye.
    Behind,
    /// `[min_px, min_py, max_px, max_py]` in pixels.
    Rect([f32; 4]),
}

fn box_footprint(
    bounds: [f64; 6],
    depth_ignored: bool,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> BoxFootprint {
    let [x0, y0, z0, x1, y1, z1] = bounds;
    if ![x0, y0, z0, x1, y1, z1].into_iter().all(f64::is_finite) {
        return BoxFootprint::Unbounded;
    }
    let (z0, z1) = if z0 <= z1 { (z0, z1) } else { (z1, z0) };
    let w = clip_w as f32;
    let h = clip_h as f32;
    let corners = [
        (x0, y0, z0),
        (x1, y0, z0),
        (x0, y1, z0),
        (x1, y1, z0),
        (x0, y0, z1),
        (x1, y0, z1),
        (x0, y1, z1),
        (x1, y1, z1),
    ];
    // The footprint alone bounds the box when the far face lands on the near
    // one: flat geometry, or a view that depth cannot move on screen.
    let corners = if z0 == z1 || depth_ignored {
        &corners[..4]
    } else {
        &corners[..]
    };
    let mut min_px = f32::INFINITY;
    let mut max_px = f32::NEG_INFINITY;
    let mut min_py = f32::INFINITY;
    let mut max_py = f32::NEG_INFINITY;
    let mut behind = 0usize;
    for &(x, y, z) in corners {
        // A corner behind the perspective eye mirrors across the screen, so the
        // projected union bounds nothing: never cull a box that straddles the
        // eye plane (#64). One whose every corner is behind it is out of sight.
        let Some(clip) =
            crate::scene::view::projection::project_clip(view_rot, eye, glam::DVec3::new(x, y, z))
        else {
            return BoxFootprint::Unbounded;
        };
        if crate::scene::view::projection::behind_eye(clip) {
            behind += 1;
            continue;
        }
        let c = clip.truncate() / clip.w;
        if !c.is_finite() {
            return BoxFootprint::Unbounded;
        }
        let px = (c.x + 1.0) * 0.5 * w;
        let py = (1.0 - c.y) * 0.5 * h;
        if px < min_px {
            min_px = px;
        }
        if px > max_px {
            max_px = px;
        }
        if py < min_py {
            min_py = py;
        }
        if py > max_py {
            max_py = py;
        }
    }
    if behind == corners.len() {
        return BoxFootprint::Behind;
    }
    if behind > 0 {
        return BoxFootprint::Unbounded;
    }
    BoxFootprint::Rect([min_px, min_py, max_px, max_py])
}

/// Whether a point's Z cannot move it on screen: a parallel projection looking
/// straight down the world Z axis at the drawing plane, i.e. the usual plan view.
///
/// `view_proj_rte` zeroes the bottom row for a parallel projection, and a
/// translated view keeps it zero, so `(0, 0, 0, 1)` proves one. Perspective
/// never qualifies — there depth also changes the scale. The tolerance is
/// relative and sits far above the f32 cosine noise of an exact plan rotation
/// (~4e-8), while keeping a view tilted by up to 1e-6 rad on the fast path.
fn parallel_view_ignores_depth(view_rot: glam::Mat4) -> bool {
    if view_rot.row(3) != glam::Vec4::W {
        return false;
    }
    let along = view_rot
        .transform_vector3(glam::Vec3::Z)
        .truncate()
        .length();
    let across = view_rot
        .transform_vector3(glam::Vec3::X)
        .truncate()
        .length()
        .max(
            view_rot
                .transform_vector3(glam::Vec3::Y)
                .truncate()
                .length(),
        )
        .max(f32::MIN_POSITIVE);
    along <= across * 1e-6
}

/// What the hatch pass does with a fill in this view: 0 leaves it out (off
/// the screen), 1 draws its triangles, 2 draws it as a dot of the pixels its
/// box covers (under 2 px on screen, where its triangles may miss every
/// sample of a pixel and the fill would be lost). `cull` is its world-XY box
/// on Z = 0 (NaN off it: never culled); `size` its XY box when it lies
/// level, at any height (NaN otherwise): a parallel view shows it at the
/// same size at any height, a perspective view only measures it on Z = 0.
pub(super) fn hatch_fill_state(
    cull: [f64; 4],
    size: [f64; 4],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> u32 {
    if aabb_offscreen(cull, view_rot, eye, clip_w, clip_h) {
        return 0;
    }
    let measured = if cull[0].is_finite() || view_rot.row(3) != glam::Vec4::W {
        cull
    } else {
        size
    };
    if aabb_below_pixel(measured, view_rot, eye, clip_w, clip_h, 2.0) {
        2
    } else {
        1
    }
}

/// Return `true` when the world-XY AABB's screen-space size is below the
/// given pixel threshold. Used by LOD passes (hatch skip, etc.) to drop
/// draw calls that wouldn't contribute a visible pixel.
fn aabb_below_pixel(
    aabb: [f64; 4],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
    threshold_px: f32,
) -> bool {
    let [x0, y0, x1, y1] = aabb;
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return false;
    }
    let w = clip_w as f32;
    let h = clip_h as f32;
    // Mirrored corners from behind the eye would fake a tiny or shifted box:
    // keep the draw call when any corner has no real projection (#64).
    let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| {
        crate::scene::view::projection::project_ndc(view_rot, eye, glam::DVec3::new(x, y, 0.0))
    });
    let mut min_px = f32::INFINITY;
    let mut max_px = f32::NEG_INFINITY;
    let mut min_py = f32::INFINITY;
    let mut max_py = f32::NEG_INFINITY;
    for c in &corners {
        let Some(c) = c else { return false };
        let px = (c.x + 1.0) * 0.5 * w;
        let py = (1.0 - c.y) * 0.5 * h;
        if px < min_px {
            min_px = px;
        }
        if px > max_px {
            max_px = px;
        }
        if py < min_py {
            min_py = py;
        }
        if py > max_py {
            max_py = py;
        }
    }
    (max_px - min_px).max(max_py - min_py) < threshold_px
}

/// The text buffers one slot draws, shared with another slot showing the
/// same text (see [`Pipeline::text_buffers`]).
#[derive(Clone)]
pub(in crate::scene) struct SharedText {
    atlas: Option<std::sync::Arc<text_gpu::TextAtlasGpu>>,
    atlas_revision: u64,
    text: Vec<text_gpu::TextChunkGpu>,
    block_text: Vec<text_gpu::BlockTextGpu>,
}

/// Logical sizes of live resources held by viewport slots and shared caches.
/// Shared handles count once. Excludes driver heaps/alignment, staging, iced
/// and ViewCube resources; Depth24Plus storage is estimated at 4 bytes/texel.
#[derive(Default, Clone, Copy, PartialEq, serde::Serialize)]
pub struct GpuLiveBytes {
    pub slots: usize,
    pub shadow: u64,
    pub render_targets: u64,
    pub text_atlas: u64,
    pub wire_arena: u64,
    pub block_geometry: u64,
    /// Levels of detail of the wire pass: thinned copies drawn far out.
    pub wire_lod: u64,
    pub wires: u64,
    pub meshes: u64,
    pub images: u64,
    pub materials: u64,
    pub text: u64,
    pub overlays: u64,
    pub hatches: u64,
    pub point_clouds: u64,
    pub other: u64,
}

impl GpuLiveBytes {
    pub fn total(&self) -> u64 {
        self.shadow
            + self.render_targets
            + self.text_atlas
            + self.wire_arena
            + self.block_geometry
            + self.wire_lod
            + self.wires
            + self.meshes
            + self.images
            + self.materials
            + self.text
            + self.overlays
            + self.hatches
            + self.point_clouds
            + self.other
    }
    fn accumulate(&mut self, other: Self) {
        self.slots += other.slots;
        self.shadow += other.shadow;
        self.render_targets += other.render_targets;
        self.text_atlas += other.text_atlas;
        self.wire_arena += other.wire_arena;
        self.block_geometry += other.block_geometry;
        self.wire_lod += other.wire_lod;
        self.wires += other.wires;
        self.meshes += other.meshes;
        self.images += other.images;
        self.materials += other.materials;
        self.text += other.text;
        self.overlays += other.overlays;
        self.hatches += other.hatches;
        self.point_clouds += other.point_clouds;
        self.other += other.other;
    }
}

impl Pipeline {
    fn collect_gpu_live<'a>(&'a self, counter: &mut gpu_memory::ResourceCounter<'a>) -> GpuLiveBytes {
        let mut bytes = GpuLiveBytes {
            slots: 1,
            ..Default::default()
        };
        bytes.shadow = counter.texture(&self._shadow_fallback_texture)
            + self
                .shadow_full
                .as_ref()
                .map_or(0, |(texture, _)| counter.texture(texture));
        bytes.render_targets = counter.texture(self.depth_view.texture())
            + counter.texture(self.msaa_view.texture())
            + counter.texture(self.resolve_view.texture())
            + self
                .wire_highlight_target
                .iter()
                .chain(&self.wire_highlight_solids)
                .flat_map(|targets| [&targets.mask, &targets.tiles, &targets.rows, &targets.halo])
                .map(|view| counter.texture(view.texture()))
                .sum::<u64>();
        bytes.text_atlas = self
            .text_atlas_gpu
            .as_ref()
            .map_or(0, |atlas| atlas.counted_gpu_bytes(counter));
        // Arenas first: draw-range WireGpu clones below must not charge them again.
        for arena in [&self.wire_arena, &self.wire_arena_mesh]
            .into_iter()
            .flatten()
        {
            bytes.wire_arena += arena.gpu_bytes(counter);
            bytes.wire_lod += arena.level_gpu_bytes(counter);
        }
        bytes.wires += counter.wires(&self.gpu_wires)
            + counter.wires(&self.wire_arena_fallback)
            + counter.wires(&self.gpu_face3d_edges);
        for buffer in self.points.buffers() {
            bytes.wires += counter.buffer(buffer);
        }
        for circle in self.gpu_circles.iter() {
            bytes.wires += counter.buffer(&circle.instance_buffer);
        }
        for ellipse in self.gpu_ellipses.iter() {
            bytes.wires += counter.buffer(&ellipse.instance_buffer);
        }
        bytes.block_geometry += counter.blocks(&self.gpu_block_wires);
        bytes.wire_lod += counter.block_lods(&self.gpu_block_wires);
        if self.overlay_blocks.use_lod {
            bytes.wire_lod += counter.block_lods(&self.gpu_overlay_block_wires);
        }
        bytes.text += counter.text(self.text_gpu.iter().flat_map(|chunk| &chunk.buffers))
            + counter.block_text(&self.block_text_gpu);
        for chunks in [
            self.gpu_mesh_batch.as_slice(),
            self.gpu_mesh_dynamic.as_slice(),
        ] {
            let (meshes, materials) = counter.meshes(chunks);
            bytes.meshes += meshes;
            bytes.materials += materials;
        }
        bytes.materials += self.mesh_default_material_memory.gpu_bytes(counter);
        for image in &self.gpu_images {
            bytes.images += image.gpu_bytes(counter);
        }
        bytes.images += self.gpu_live_map.gpu_bytes(counter);
        bytes.point_clouds += self.gpu_point_clouds.gpu_bytes(counter);
        bytes.hatches +=
            self.hatch_gpu.gpu_bytes(counter) + self.hatch_translucent_gpu.gpu_bytes(counter);
        for wipeout in self.gpu_wipeouts.iter() {
            bytes.hatches +=
                counter.buffer(&wipeout.vertex_buffer) + counter.buffer(&wipeout.instance_buffer)
                + counter.buffer(&wipeout.uniform_buffers[0])
                + counter.buffer(&wipeout.uniform_buffers[1]);
        }
        if let Some(fill) = &self.gpu_face3d_fill {
            for chunk in fill.chunks_3d.iter().chain(&fill.chunks_2d) {
                bytes.meshes += counter.buffer(&chunk.vertex_buffer);
            }
            for chunk in fill.block_chunks_3d.iter().chain(&fill.block_chunks_2d) {
                bytes.meshes +=
                    counter.buffer(&chunk.vertex_buffer) + counter.buffer(&chunk.instance_buffer);
            }
        }
        bytes.overlays += counter.wires(&self.gpu_selected_wires)
            + counter.wires(&self.solid_edges.wires)
            + counter.wires(&self.gpu_preview_wires)
            + counter.text(&self.text_highlight_gpu)
            + counter.text(&self.text_preview_gpu)
            + counter.block_text(&self.block_text_highlight_gpu)
            + counter.wires(&self.gpu_overlay_wires)
            + self.plan_preview.as_ref().map_or(0, |(_, plan)| counter.wires(&plan.wires))
            + counter.text(
                self.overlay_text_gpu
                    .iter()
                    .flat_map(|chunk| &chunk.buffers),
            )
            + counter.block_text(&self.overlay_block_text_gpu);
        bytes.block_geometry += counter.blocks(&self.gpu_selected_block_wires)
            + counter.blocks(&self.solid_edges.blocks)
            + counter.blocks(&self.gpu_preview_block_wires)
            + counter.blocks(&self.gpu_overlay_block_wires);
        for circle in self
            .gpu_selected_circles
            .iter()
            .chain(&self.solid_edges.circles)
            .chain(&self.gpu_preview_circles)
            .chain(&self.gpu_overlay_circles)
        {
            bytes.overlays += counter.buffer(&circle.instance_buffer);
        }
        for ellipse in self
            .gpu_selected_ellipses
            .iter()
            .chain(&self.solid_edges.ellipses)
            .chain(&self.gpu_preview_ellipses)
            .chain(&self.gpu_overlay_ellipses)
        {
            bytes.overlays += counter.buffer(&ellipse.instance_buffer);
        }
        for wires in self.highlight_wire_cache.values() {
            bytes.overlays += counter.wires(wires);
        }
        for chunk in self.highlight_wire_chunks.values() {
            bytes.overlays += counter.wires(&chunk.gpu);
        }
        if let Some(cache) = &self.selected_highlight_gpu_cache {
            bytes.overlays += counter.wires(&cache.wires)
                + counter.text(&cache.text)
                + counter.block_text(&cache.block_text);
            bytes.block_geometry += counter.blocks(&cache.blocks);
            for circle in &cache.circles {
                bytes.overlays += counter.buffer(&circle.instance_buffer);
            }
            for ellipse in &cache.ellipses {
                bytes.overlays += counter.buffer(&ellipse.instance_buffer);
            }
        }
        for chunk in &self.silhouette_chunks {
            bytes.overlays +=
                counter.buffer(&chunk.vertex_buffer) + counter.buffer(&chunk.instance_buffer);
        }
        for group in self.silhouette_source_groups.iter() {
            for (buffer, _) in &group.instance_buffers {
                bytes.overlays += counter.buffer(buffer);
            }
        }
        if let Some((buffer, _)) = &self.clip_boundary {
            bytes.other += counter.buffer(buffer);
        }
        bytes.other += counter.buffer(&self.uniform_buffer)
            + counter.buffer(&self.selection_uniform_buffer)
            + counter.buffer(&self.blit_uniform_buffer)
            + counter.texture(&self.background_texture)
            + counter.texture(&self.environment_texture);
        bytes
    }
}

/// Rendered frames a slot nobody draws keeps what it holds.
const SLOT_IDLE_FRAMES: u64 = 64;
/// Idle slots of each kind kept whole while the budget holds them
/// ([`MultiPipeline::idle_slots_within`]).
const KEPT_IDLE_ARENAS: usize = 4;
/// A budget sweep can fall just two frames after switching tabs. Give one
/// recent, expensive upload at most one sweep interval from its last
/// use, independent of the phase of the global frame counter.
const BUDGET_INTERVAL: u64 = 16;
const DEFAULT_VIEW_MIB: u64 = 512;

#[derive(Clone, Copy)]
struct ViewVisit {
    slot: usize,
    instance: u64,
    drawn: iced::time::Instant,
}

impl ViewVisit {
    fn recent(self, instance: u64, idle: u64, age: std::time::Duration) -> bool {
        self.instance == instance
            && (URGENT_IDLE_FRAMES..BUDGET_INTERVAL).contains(&idle)
            && age < std::time::Duration::from_secs(4)
    }
}

/// Only defer discarding a large block upload. The slot gives back its
/// targets as usual. The incremental cost of its uploads must itself fit
/// the cache limit, even when the visible sheet alone exceeds that limit.
fn recent_uploads_fit(bytes: GpuLiveBytes, budget: u64) -> bool {
    // At 64 bytes per storage segment, a million segments to upload again.
    const LARGE_BLOCKS: u64 = 64 << 20;
    bytes.block_geometry >= LARGE_BLOCKS
        && bytes.total() - bytes.render_targets - bytes.shadow <= budget.min(DEFAULT_VIEW_MIB << 20)
}

/// A layout may also hold a large raster set. Leave at least a sixteenth
/// of RAM free and use at most half the rest for a quick return. This only
/// tightens the GPU limit and grants nothing without memory information.
fn layout_return_budget(budget: u64, total: u64, free: Option<u64>) -> u64 {
    if total == 0 {
        return 0;
    }
    budget.min(free.unwrap_or(0).saturating_sub(total / 16) / 2)
}

/// GPU bytes the views may hold: the slots on screen plus the idle slots that
/// keep their uploads for a quick way back (other open drawings, other
/// layouts, viewports off the canvas). Tunable with `OCS_GPU_VIEW_CACHE_MB`;
/// 512 MiB by default.
fn gpu_view_budget() -> u64 {
    std::env::var("OCS_GPU_VIEW_CACHE_MB")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_VIEW_MIB)
        .saturating_mul(1 << 20)
}
/// The same under memory pressure.
const URGENT_IDLE_FRAMES: u64 = 2;
/// Rendered frames a slot nobody draws keeps its render targets, which are
/// sized to its viewport and quick to make again (a few milliseconds): only
/// the frame they hold for a blit is lost, and the slot draws once more on
/// its way back. The window draws only when something changes, so the
/// [`SLOT_IDLE_FRAMES`] a slot keeps its uploads can take minutes, and the
/// targets of a layout left behind (~150 MiB for a full-window slot) would
/// stay all that time.
const TARGETS_IDLE_FRAMES: u64 = URGENT_IDLE_FRAMES;

/// What an idle slot gives back ([`idle_release`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IdleRelease {
    Keep,
    /// Its render targets ([`Pipeline::release_render_targets`]).
    Targets,
    /// Everything ([`Pipeline::release_heavy_resources`]).
    Everything,
}

/// What a slot nobody drew for `idle` rendered frames gives back.
///
/// A viewport of the layout on screen that the zoom or a pan left off the
/// canvas comes back with the next zoom or pan, and rebuilding what it draws
/// took 0.56-0.77 s a viewport on a sheet of nine. While the device is healthy
/// it gives back only its render targets; under memory pressure, or once no
/// layout on screen has left it off the canvas for [`SLOT_IDLE_FRAMES`], it
/// goes like any other slot. Until then, any idle slot that still holds
/// render targets gives them back after [`TARGETS_IDLE_FRAMES`].
fn idle_release(
    idle: u64,
    urgent: bool,
    off_canvas: bool,
    holds_targets: bool,
    holds_uploads: bool,
) -> IdleRelease {
    let after = if urgent {
        URGENT_IDLE_FRAMES
    } else {
        SLOT_IDLE_FRAMES
    };
    if idle < after {
        if !urgent && holds_targets && idle >= TARGETS_IDLE_FRAMES {
            IdleRelease::Targets
        } else {
            IdleRelease::Keep
        }
    } else if off_canvas && !urgent {
        if holds_targets {
            IdleRelease::Targets
        } else {
            IdleRelease::Keep
        }
    } else if holds_targets || holds_uploads {
        IdleRelease::Everything
    } else {
        // Nothing to give back: releasing again would only churn the render
        // targets it just rebuilt at their smallest size.
        IdleRelease::Keep
    }
}

/// A part of a view's overlay uploaded once for every view drawing it alike
/// (`MultiPipeline::shared_overlays`).
#[derive(Default)]
pub struct SharedOverlayGpu {
    pub(in crate::scene) wires: Vec<WireGpu>,
    late: Vec<WireGpu>,
    pub(in crate::scene) block_wires: Vec<BlockWireGpu>,
    pub(in crate::scene) circles: Vec<CircleGpu>,
    pub(in crate::scene) ellipses: Vec<EllipseGpu>,
    pub(in crate::scene) block_text: Vec<text_gpu::BlockTextGpu>,
}

/// The mesh depth a render left for one viewport: the top-left `width` ×
/// `height` texels of `texture` (`Depth32Float`), whose texel (0, 0) is
/// pixel `origin` of the target it was drawn on.
pub struct MeshDepthSource<'a> {
    pub texture: &'a wgpu::Texture,
    pub width: u32,
    pub height: u32,
    pub origin: [u32; 2],
}

impl MultiPipeline {
    /// The depth of the filled meshes and 3-D faces of the viewport drawn as
    /// `instance_id` in the last render, the same depth that hid what lies
    /// behind them in its image. `None` when no slot drew it.
    ///
    /// Also `None` when that depth hides nothing: the visual style shows
    /// the faces see-through, so the depth pass only cleared it.
    pub fn mesh_depth_source(&self, instance_id: u64) -> Option<MeshDepthSource<'_>> {
        let inner = self.inners.get(*self.slot_by_instance.get(&instance_id)?)?;
        if !inner.mesh_depth_copy || !inner.meshes_hide_2d {
            return None;
        }
        let placement = inner.viewport?;
        Some(MeshDepthSource {
            texture: &inner.mesh_depth_texture,
            width: inner.depth_texture_size.width,
            height: inner.depth_texture_size.height,
            origin: placement.surface_origin(),
        })
    }

    /// Let every slot's mesh depth be copied out, for a headless pipeline
    /// on a device that copies depth textures to buffers. The targets are
    /// made anew at their next size check.
    pub fn enable_mesh_depth_copy(&mut self) {
        self.mesh_depth_copy = true;
        for inner in &mut self.inners {
            inner.mesh_depth_copy = true;
            inner.alloc_size = Size::new(0, 0);
        }
    }
}

impl MultiPipeline {
    /// After a panic in `prepare` the caches can be half written: forget
    /// them, so that the next draw builds them again.
    pub(in crate::scene) fn forget_after_draw_panic(&mut self) {
        self.wire_buffer_cache.clear();
        self.shared_overlays.clear();
        self.text_atlas = None;
        self.analytic_base = None;
        self.analytic_base_unshared = None;
        self.hidden_placements.clear();
        self.mesh_batch_cache.clear();
        self.block_geometry.clear();
        self.previous_overlay = Default::default();
        for inner in &mut self.inners {
            inner.forget_cached_keys();
        }
    }

    /// A closed scene no longer owns any GPU slot, even on the Start tab.
    pub(in crate::scene) fn release_closed_slots(&mut self, device: &wgpu::Device) -> usize {
        let mut released = 0;
        for inner in &mut self.inners {
            if inner.slot_id != u64::MAX && inner.slot_owner.strong_count() == 0 {
                self.slot_by_instance.remove(&inner.slot_id);
                inner.release_heavy_resources(device);
                inner.slot_id = u64::MAX;
                released += 1;
            }
        }
        if released > 0 {
            self.prune_shared_resources();
        }
        released
    }

    /// Give back everything a headless capture uploaded: every slot's render
    /// targets and uploads, the caches the slots share and this thread's
    /// raster tiles.
    ///
    /// The GUI frees a slot when its scene closes or after it sits idle for a
    /// number of frames. A headless capture has neither: its viewports belong
    /// to a scene that stays open, and no later frame ages them, so each
    /// layout captured kept its slots, sized to the capture, and its raster
    /// tiles until the device ran out of memory. Each capture is drawn
    /// whole from the scene, so there is nothing to keep between two.
    /// Returns the number of slots that held something.
    pub fn release_after_capture(&mut self, device: &wgpu::Device) -> usize {
        let mut released = 0;
        for inner in &mut self.inners {
            if inner.slot_id != u64::MAX
                || inner.alloc_size != Size::new(0, 0)
                || inner.shadow_full.is_some()
            {
                released += 1;
            }
            inner.release_heavy_resources(device);
            inner.slot_id = u64::MAX;
            inner.slot_owner = std::sync::Weak::new();
        }
        self.slot_by_instance.clear();
        self.wire_buffer_cache.clear();
        self.mesh_batch_cache.clear();
        self.block_geometry.clear();
        self.previous_overlay = Default::default();
        image_gpu::release_tile_cache();
        live_map_gpu::release_uploaded();
        released
    }

    fn prune_shared_resources(&mut self) {
        self.wire_buffer_cache.retain(|_, entry| {
            std::sync::Arc::strong_count(&entry.0) > 1
                || std::sync::Arc::strong_count(&entry.1) > 1
                || std::sync::Arc::strong_count(&entry.3) > 1
                || std::sync::Arc::strong_count(&entry.4) > 1
        });
        self.mesh_batch_cache
            .retain(|_, entry| std::sync::Arc::strong_count(&entry.1) > 1);
        self.block_geometry.clear();
        self.previous_overlay = Default::default();
        self.prune_shared_overlays();
        self.hidden_placements.retain(|_, copy| copy.upgrade().is_some());
        if self.inners.iter().all(|inner| inner.slot_id == u64::MAX) {
            self.analytic_base = None;
            self.analytic_base_unshared = None;
        }
    }

    /// Hand `slot` the glyph atlas the other slots draw with.
    ///
    /// The atlas is the process's one CPU atlas, so every slot uploaded the
    /// same texture: a sheet of thirty viewports held thirty copies, about
    /// 450 MB of video memory. The first slot to need a newer revision
    /// brings the copy up to date, and the rest take it.
    pub(in crate::scene) fn share_text_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot: usize) {
        let Ok(revision) = crate::text::sdf_atlas::text_atlas().lock().map(|atlas| atlas.revision()) else {
            return;
        };
        let inner = &mut self.inners[slot];
        match &self.text_atlas {
            Some((shared, atlas)) if *shared == revision => {
                if !inner
                    .text_atlas_gpu
                    .as_ref()
                    .is_some_and(|own| std::sync::Arc::ptr_eq(own, atlas))
                {
                    inner.text_atlas_gpu = Some(std::sync::Arc::clone(atlas));
                }
                inner.text_atlas_revision = revision;
            }
            _ => {
                // Holding the shared copy, it writes the new glyphs into it in
                // place when they fit, as each slot did into its own.
                inner.sync_text_atlas(device, queue);
                self.text_atlas = inner
                    .text_atlas_gpu
                    .as_ref()
                    .map(|atlas| (inner.text_atlas_revision, std::sync::Arc::clone(atlas)));
            }
        }
    }

    /// Forget the overlay parts no slot draws any longer.
    pub(in crate::scene) fn prune_shared_overlays(&mut self) {
        self.shared_overlays.retain(|_, part| part.strong_count() > 0);
    }

    fn visit(&self, slot: usize) -> ViewVisit {
        ViewVisit {
            slot,
            instance: self.inners[slot].slot_id,
            drawn: iced::time::Instant::now(),
        }
    }

    pub(in crate::scene) fn note_model_slot(&mut self, slot: usize) {
        self.last_model = Some(self.visit(slot));
    }

    pub(in crate::scene) fn note_layout_slot(&mut self, slot: Option<usize>) {
        self.last_viewport = slot.map(|slot| self.visit(slot));
    }

    fn recent_view(&self, reserved: &[usize]) -> Option<usize> {
        let visit = if self.last_model.is_some_and(|model| {
            reserved == [model.slot] && self.inners[model.slot].slot_id == model.instance
        }) {
            self.last_viewport?
        } else {
            self.last_model?
        };
        let candidate = self.inners.get(visit.slot)?;
        let idle = self
            .slot_clock
            .saturating_sub(self.slot_last_used[visit.slot]);
        if reserved.contains(&visit.slot)
            || candidate.slot_owner.strong_count() == 0
            || !visit.recent(candidate.slot_id, idle, visit.drawn.elapsed())
            || !reserved.iter().any(|&index| {
                self.inners
                    .get(index)
                    .is_some_and(|view| view.slot_owner.ptr_eq(&candidate.slot_owner))
            })
        {
            return None;
        }
        Some(visit.slot)
    }

    fn defer_uploads(&mut self, slot: usize, reserved: &[usize], budget: u64) -> bool {
        let mut counter = gpu_memory::ResourceCounter::default();
        for &index in reserved {
            if let Some(view) = self.inners.get(index) {
                view.collect_gpu_live(&mut counter);
            }
        }
        let view = &self.inners[slot];
        if self.last_model.is_some_and(|model| model.slot == slot) {
            return recent_uploads_fit(view.collect_gpu_live(&mut counter), budget);
        }
        // Count only this viewport's raster uploads separately. Live maps
        // and any other images still count against the retained bytes.
        let raster: u64 = view
            .gpu_images
            .iter()
            .map(|image| image.gpu_bytes(&mut counter))
            .sum();
        let bytes = view.collect_gpu_live(&mut counter);
        if !recent_uploads_fit(bytes, budget) {
            return false;
        }
        let limit = layout_return_budget(
            budget.min(DEFAULT_VIEW_MIB << 20),
            ocs_base::sysinfo::system_info().ram_total,
            ocs_base::sysinfo::available_memory(),
        );
        if !recent_uploads_fit(bytes, limit) {
            return false;
        }
        if bytes.total() - bytes.render_targets - bytes.shadow + raster > limit {
            // sync_images must upload again even at an unchanged camera.
            let view = &mut self.inners[slot];
            view.gpu_images.clear();
            view.cached_image_source = None;
            view.render_sig = u64::MAX;
        }
        true
    }

    /// Release cold slots after 64 frames, or two frames under memory pressure.
    /// Current and previous frame slots remain reserved for sibling widgets.
    /// While the device is healthy, a viewport of the layout on screen that is
    /// off the canvas gives back only its render targets ([`idle_release`]),
    /// and idle slots that own a wire arena keep it as long as the GPU budget
    /// holds them ([`Self::idle_slots_within`]).
    pub fn release_idle_slots(
        &mut self,
        device: &wgpu::Device,
        reserved: &[usize],
        urgent: bool,
    ) -> usize {
        // Other shader widgets may prepare later in this frame. Keep every
        // slot used in this or the previous frame, even under memory pressure.
        let now = self.slot_clock;
        let tick = now.is_multiple_of(BUDGET_INTERVAL);
        let budget = gpu_view_budget();
        let keep_off_canvas = !crate::scene::Scene::low_memory_viewing();
        let recent = if !urgent && keep_off_canvas && (tick || self.deferred_view.is_some()) {
            self.recent_view(reserved)
        } else {
            None
        };
        // Between sweeps recheck only the deferred slot. A return cancels
        // the deferral without advancing another slot's eviction.
        let expired = self.deferred_view.filter(|&slot| {
            !urgent
                && !tick
                && recent != Some(slot)
                && !reserved.contains(&slot)
                && self.gpu_live_bytes().total() > budget
        });
        // Past the budget, the idle slots that are not kept go after two idle
        // frames instead of 64.
        let over_budget = !urgent
            && tick
            && self.inners.iter().enumerate().any(|(index, inner)| {
                !reserved.contains(&index)
                    && now.saturating_sub(self.slot_last_used[index]) >= URGENT_IDLE_FRAMES
                    && (inner.wire_arena.is_some()
                        || inner.wire_arena_mesh.is_some()
                        || inner.alloc_size != Size::new(0, 0)
                        || inner.shadow_full.is_some()
                        || self.deferred_view == Some(index))
            })
            && self.gpu_live_bytes().total() > budget;
        // Levels of detail off the screen go before any idle view's arena:
        // first, and the budget is weighed again without them.
        if urgent || over_budget {
            self.previous_overlay = Default::default();
            let lod_now = self.lod_now();
            self.shed_lod_levels(lod_now, 0, reserved);
        }
        let budget_pressure = over_budget && self.gpu_live_bytes().total() > budget;
        if urgent || tick || recent.is_none() {
            self.deferred_view = recent
                .filter(|&slot| budget_pressure && self.defer_uploads(slot, reserved, budget));
            if let Some(slot) = self.deferred_view.filter(|_| crate::perf::enabled()) {
                if self.last_model.is_some_and(|model| model.slot == slot) {
                    crate::perf_record!("[perf] model-return deferred frame={now}");
                } else {
                    crate::perf_record!("[perf] layout-return deferred frame={now}");
                }
            }
        }
        let off_canvas: Vec<bool> = self
            .slot_last_off_canvas
            .iter()
            .map(|&last| {
                keep_off_canvas && last != 0 && now.saturating_sub(last) < SLOT_IDLE_FRAMES
            })
            .collect();
        if urgent {
            self.kept_idle_slots.clear();
        } else if tick {
            self.kept_idle_slots = self.idle_slots_within(budget, reserved, &off_canvas);
        }
        let kept_arenas: Vec<(usize, bool)> = self
            .kept_idle_slots
            .iter()
            .copied()
            .filter(|&(index, _)| {
                let inner = &self.inners[index];
                !reserved.contains(&index)
                    && (inner.wire_arena.is_some() || inner.wire_arena_mesh.is_some())
            })
            .collect();
        let (mut released, mut parked) = (0, 0);
        for index in 0..self.inners.len() {
            if reserved.contains(&index) {
                continue;
            }
            let inner = &self.inners[index];
            let holds_targets = inner.alloc_size != Size::new(0, 0) || inner.shadow_full.is_some();
            let idle = now.saturating_sub(self.slot_last_used[index]);
            if kept_arenas.iter().any(|&(kept, _)| kept == index) {
                // A kept slot holds on to its uploads; its render targets,
                // sized to the window, are quick to make again.
                if holds_targets && idle >= TARGETS_IDLE_FRAMES {
                    self.inners[index].release_render_targets(device);
                    parked += 1;
                }
                continue;
            }
            let holds_uploads = inner.targets_released
                || inner.wire_arena.is_some()
                || inner.wire_arena_mesh.is_some();
            let release_now = urgent
                || expired == Some(index)
                || (budget_pressure && self.deferred_view != Some(index));
            match idle_release(
                idle,
                release_now,
                off_canvas[index],
                holds_targets,
                holds_uploads,
            ) {
                IdleRelease::Keep => {}
                IdleRelease::Targets => {
                    self.inners[index].release_render_targets(device);
                    parked += 1;
                }
                IdleRelease::Everything => {
                    self.inners[index].release_heavy_resources(device);
                    released += 1;
                }
            }
        }
        if parked > 0 && crate::perf::enabled() {
            crate::perf_record!("[perf] slots-parked n={parked} slots={}", self.inners.len());
        }
        if released > 0 {
            self.prune_shared_resources();
        }
        released
    }

    /// The idle slots that own a wire arena and keep it, while the slots on
    /// screen and these stay within `budget` bytes, each with whether it keeps
    /// its render targets too.
    ///
    /// Going back to a layout, a viewport or another open drawing whose slot
    /// kept its arena needs no rebuild of the drawing on the GPU (~200 ms for
    /// a million segments; up to a second for a tab switch between 20 open
    /// drawings, #2304). Off-canvas viewports of the layout on screen and the
    /// other idle slots each have [`KEPT_IDLE_ARENAS`] seats, the most
    /// recently used, that keep the slot whole: ranked together, four
    /// off-canvas owners would push out the slot that lends its arena to the
    /// viewports on the canvas. Past those seats, idle slots keep their arena
    /// and give back their render targets, the most recently used first, as
    /// many as the budget holds.
    fn idle_slots_within(
        &self,
        budget: u64,
        reserved: &[usize],
        off_canvas: &[bool],
    ) -> Vec<(usize, bool)> {
        let owners = |off: bool| {
            let mut owners: Vec<usize> = (0..self.inners.len())
                .filter(|&index| !reserved.contains(&index) && off_canvas[index] == off)
                .filter(|&index| {
                    let inner = &self.inners[index];
                    inner.wire_arena.is_some() || inner.wire_arena_mesh.is_some()
                })
                .collect();
            owners.sort_unstable_by_key(|&index| std::cmp::Reverse(self.slot_last_used[index]));
            owners
        };
        let mut off = owners(true);
        off.truncate(KEPT_IDLE_ARENAS);
        let others = owners(false);
        if off.is_empty() && others.is_empty() {
            return Vec::new();
        }
        let ranked = others
            .iter()
            .take(KEPT_IDLE_ARENAS)
            .map(|&index| (index, true))
            .chain(off.into_iter().map(|index| (index, true)))
            .chain(others.iter().skip(KEPT_IDLE_ARENAS).map(|&index| (index, false)));
        let mut counter = gpu_memory::ResourceCounter::default();
        let mut total: u64 = reserved
            .iter()
            .filter_map(|&index| self.inners.get(index))
            .map(|inner| inner.collect_gpu_live(&mut counter).total())
            .sum();
        let mut kept = Vec::new();
        for (index, whole) in ranked {
            let bytes = self.inners[index].collect_gpu_live(&mut counter);
            total += if whole {
                bytes.total()
            } else {
                bytes.total() - bytes.render_targets - bytes.shadow
            };
            if total > budget {
                break;
            }
            kept.push((index, whole));
        }
        kept
    }

    /// Sum across slots, plus the caches held once for all of them.
    pub fn gpu_live_bytes(&self) -> GpuLiveBytes {
        let mut total = GpuLiveBytes::default();
        let mut counter = gpu_memory::ResourceCounter::default();
        for inner in &self.inners {
            total.accumulate(inner.collect_gpu_live(&mut counter));
        }
        // Cold cached resources are still live even without an active slot.
        for entry in self.wire_buffer_cache.values() {
            total.wires += counter.wires(&entry.0);
            total.block_geometry += counter.blocks(&entry.1);
            for circle in entry.3.iter() {
                total.wires += counter.buffer(&circle.instance_buffer);
            }
            for ellipse in entry.4.iter() {
                total.wires += counter.buffer(&ellipse.instance_buffer);
            }
        }
        for entry in self.mesh_batch_cache.values() {
            let (meshes, materials) = counter.meshes(&entry.1);
            total.meshes += meshes;
            total.materials += materials;
        }
        total
    }
}

/// `wire` drawn with the thinned segments of `level` (storage mode): the
/// arena's constants and placements, the level's vertex `range`. The arena is
/// bound (`bind_block_arena`).
fn draw_block_wire_level(
    pass: &mut wgpu::RenderPass<'_>,
    wire: &wire_gpu::BlockWireGpu,
    level: &wire_lod::BlockLevel,
    (first, count): (u32, u32),
) {
    pass.set_bind_group(1, level.bind_group.as_ref(), &[wire.const_offset]);
    pass.draw(
        first..first + count,
        wire.first_instance..wire.first_instance + wire.instance_count,
    );
}

fn draw_wire(pass: &mut wgpu::RenderPass<'_>, wire: &WireGpu) {
    if let Some(constants) = &wire.const_bind_group {
        pass.set_bind_group(1, constants.as_ref(), &[]);
    }
    pass.set_vertex_buffer(0, wire.instance_buffer.slice(..));
    pass.draw(0..6, wire.first_instance..wire.first_instance + wire.instance_count);
}

/// Bind one block-wire batch and draw it. All draw loops go through
/// `bind_block_arena` and `draw_block_wire`, so they cannot drift apart.
fn bind_and_draw_block_wire(pass: &mut wgpu::RenderPass<'_>, wire: &wire_gpu::BlockWireGpu) {
    bind_block_arena(pass, wire);
    draw_block_wire(pass, wire);
}

/// Bind the vertex buffers of the arena a block-wire batch is in.
///
/// The two pipeline modes lay the vertex slots out differently — packed puts
/// the six-per-segment geometry in slot 0 and the placements in slot 1, while
/// storage has no geometry vertex buffer at all and the placements become slot
/// 0.
fn bind_block_arena(pass: &mut wgpu::RenderPass<'_>, wire: &wire_gpu::BlockWireGpu) {
    let arena = wire.arena.as_ref();
    match &arena.vertex_buffer {
        Some(vertices) => {
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_vertex_buffer(1, arena.instance_buffer.slice(..));
        }
        None => pass.set_vertex_buffer(0, arena.instance_buffer.slice(..)),
    }
}

/// Draw one block-wire batch, its arena bound.
///
/// Many definitions share one arena, so the batch addresses its own slice of
/// it: a dynamic offset for its constants, `first_vertex` for its segments and
/// `first_instance` for its placements. A batch drawn at a level of detail
/// goes through `draw_block_wire_level` instead.
fn draw_block_wire(pass: &mut wgpu::RenderPass<'_>, wire: &wire_gpu::BlockWireGpu) {
    pass.set_bind_group(1, wire.arena.bind_group.as_ref(), &[wire.const_offset]);
    pass.draw(
        wire.first_vertex..wire.first_vertex + wire.vertex_count,
        wire.first_instance..wire.first_instance + wire.instance_count,
    );
}

/// A square `Depth32Float` render target for the shadow pass. `side` is 1 for
/// the placeholder that keeps the frame bind group satisfied while shadows are
/// off, and `SHADOW_MAP_SIZE` for the real thing.
fn create_shadow_texture(device: &wgpu::Device, side: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadow.texture"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

/// Fragment options of a 2D pipeline drawn over everything, such as the
/// selection or a preview: meshes do not hide it either.
fn over_meshes_options() -> wgpu::PipelineCompilationOptions<'static> {
    wgpu::PipelineCompilationOptions {
        constants: &[("hidden_by_meshes", 0.0)],
        ..Default::default()
    }
}

/// The highest place in the draw order of a see-through line among `wires`. A
/// block with such a line in it counts up to the top of its own place. The
/// shaders draw a line of the same alpha see-through (`left_to_other_pass` in
/// draw_order.wgsl).
fn top_see_through(
    wires: &[WireModel],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> f32 {
    let mut blocks = rustc_hash::FxHashMap::default();
    wires
        .iter()
        .filter(|wire| shows_through(wire, &mut blocks))
        .map(|wire| {
            let depth = wire_gpu::fast_parse_u64(&wire.name).and_then(|h| depth_map.get(&h));
            match depth {
                Some([depth, half]) if wire.stub().is_some() => depth + half,
                _ => wire_gpu::wire_draw_depth(wire, depth_map),
            }
        })
        .fold(NOTHING_SEE_THROUGH, f32::max)
}

/// `blocks` remembers the answer for the lines the copies of a block share.
fn shows_through(
    wire: &WireModel,
    blocks: &mut rustc_hash::FxHashMap<*const Vec<WireModel>, bool>,
) -> bool {
    let Some(stub) = wire.stub() else {
        return wire.color[3] < 0.999;
    };
    let block = std::sync::Arc::as_ptr(&stub.prototype);
    if let Some(known) = blocks.get(&block) {
        return *known;
    }
    let found = stub.prototype.iter().any(|line| shows_through(line, blocks));
    blocks.insert(block, found);
    found
}

/// Fragment options of the first pass of lines: the see-through ones are left
/// to the later pass (`line_pass` in draw_order.wgsl).
fn solid_lines_options() -> wgpu::PipelineCompilationOptions<'static> {
    wgpu::PipelineCompilationOptions {
        constants: &[("line_pass", 1.0)],
        ..Default::default()
    }
}

/// Fragment options of the later pass, which draws only the see-through lines.
fn see_through_lines_options() -> wgpu::PipelineCompilationOptions<'static> {
    wgpu::PipelineCompilationOptions {
        constants: &[("line_pass", 2.0)],
        ..Default::default()
    }
}

/// Fragment options of a 2D pipeline that tests depth with `compare`: one
/// that draws whatever the depth is draws over the meshes too.
fn draw_order_options(compare: wgpu::CompareFunction) -> wgpu::PipelineCompilationOptions<'static> {
    if compare == wgpu::CompareFunction::Always {
        over_meshes_options()
    } else {
        wgpu::PipelineCompilationOptions::default()
    }
}

/// Pixels the selection pass draws a highlighted line in front of where it
/// lies, in an orthographic view (`selection_pull` in the wire shaders).
/// Without it the highlight of a solid's edge ties in depth with the same
/// edge as a style with edges draws it, and loses part of its pixels;
/// where the outline is thinned (`outline_detail`) its chords cut inside a
/// curve by up to half a pixel and would lose all of them.
const SELECTION_PULL: f64 = 1.0;

/// Format of the mesh depth target, `Pipeline::mesh_depth_view`.
/// Share of the draw order the 3-D wireframe keeps. That style lets true
/// depth decide between objects at different heights, so the order has to
/// stay far below any real gap in depth; a hundredth of it still settles
/// which of two objects in one plane, such as a line on a hatch, is on top.
pub const WIREFRAME_3D_DRAW_ORDER_SHARE: f32 = 0.01;

const MESH_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub(in crate::scene) fn create_mesh_depth_texture(
    device: &wgpu::Device,
    size: Size<u32>,
    copyable: bool,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer.mesh_depth_texture"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: MESH_DEPTH_FORMAT,
        // COPY_SRC only where a plot reads it back, to hide the edges it
        // draws over a shaded viewport's raster
        // (`MultiPipeline::mesh_depth_source`).
        usage: if copyable {
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
        },
        view_formats: &[],
    })
}

fn create_depth_texture(device: &wgpu::Device, size: Size<u32>) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer.depth_texture"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: msaa_samples(),
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth24PlusStencil8,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// The row-distance buffer and finished halo.
const HALO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The highlight overlay (`mask`, the highlighted objects in their
/// highlight colour) and the full-size textures the halo is found in: the
/// nearest highlight per row (`rows`) and the halo itself (`halo`). Each
/// `_input` bind group lets the next pass read its texture; `glow_input` gives the composite the halo and the mask.
struct HaloTargets {
    glow: bool,
    tiles: wgpu::TextureView,
    tile_input: wgpu::BindGroup,
    mask: wgpu::TextureView,
    rows: wgpu::TextureView,
    halo: wgpu::TextureView,
    mask_input: wgpu::BindGroup,
    rows_input: wgpu::BindGroup,
    glow_input: wgpu::BindGroup,
}

fn create_resolve_texture(
    device: &wgpu::Device,
    size: Size<u32>,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer.resolve_texture"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn create_msaa_texture(
    device: &wgpu::Device,
    size: Size<u32>,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer.msaa_texture"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: msaa_samples(),
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// Mesh-set address → (the set, its packed GPU batch). The weak handle proves
/// the address still names the same set.
pub type MeshBatchCache = rustc_hash::FxHashMap<
    usize,
    (
        std::sync::Weak<MeshList>,
        std::sync::Arc<Vec<mesh_gpu::MeshBatchChunk>>,
    ),
>;

/// Holds one inner `Pipeline` per viewport drawn this frame. A single
/// shader widget owns one `MultiPipeline`; the unified renderer grows the
/// `inners` vector to match the viewport count and draws each into its own
/// screen rectangle. Inner `Pipeline` code (upload / LOD / render / blit)
/// is unchanged — it just runs once per viewport.
pub struct MultiPipeline {
    pub inners: Vec<Pipeline>,
    format: wgpu::TextureFormat,
    /// Stable viewport identity → pipeline slot map. Paper viewports used to
    /// occupy slots by their current list position, so switching layouts or
    /// scrolling a sheet could assign an existing viewport to a different
    /// slot and throw away all of its GPU caches. Keep the association across
    /// tab switches and only recycle genuinely cold slots.
    pub slot_by_instance: rustc_hash::FxHashMap<u64, usize>,
    slot_last_used: Vec<u64>,
    /// The `slot_clock` of the last frame that left this slot's viewport off
    /// the canvas of the layout on screen ([`Self::note_off_canvas`]); 0 =
    /// never.
    slot_last_off_canvas: Vec<u64>,
    /// The scene's geometry epoch when this slot was last drawn; `u64::MAX` =
    /// never.
    slot_drawn_epoch: Vec<u64>,
    /// Idle slots that keep their uploads, as many as [`gpu_view_budget`]
    /// holds, each with whether it keeps its render targets too; weighed every
    /// 16 frames ([`Self::release_idle_slots`]).
    kept_idle_slots: Vec<(usize, bool)>,
    /// Remember the last visit on either side of a tab switch without
    /// holding any resources. Only one idle slot can be deferred at a time.
    last_model: Option<ViewVisit>,
    last_viewport: Option<ViewVisit>,
    deferred_view: Option<usize>,
    slot_clock: u64,
    pub frame_rendered: std::sync::atomic::AtomicBool,
    pub(in crate::scene) pending_frame_memory: std::sync::atomic::AtomicU64,
    /// The frames whose draw panicked, so that their data is not drawn again.
    pub draw_faults: crate::scene::view::draw_guard::DrawFaults,
    pub gpu_error_epoch: usize,
    /// Consecutive frames that each reported new device errors.
    pub gpu_error_streak: u32,
    /// Consecutive frames without new device errors.
    pub gpu_clean_frames: u32,
    /// Definition geometry shared across viewport slots.
    pub block_geometry: wire_gpu::BlockGeometryCache,
    pub(in crate::scene) previous_overlay: wire_gpu::PreviousOverlay,
    /// Solid-mesh batches shared across slots, keyed by mesh-set identity.
    pub mesh_batch_cache: MeshBatchCache,
    /// The shared base's block, circle and ellipse uploads with their recorded
    /// placements, keyed like a slot's `analytic_key`: views freezing layers
    /// each draw a copy of the placements (`Pipeline::hide_analytic`).
    pub(in crate::scene) analytic_base: Option<(u64, AnalyticCopy)>,
    /// The `analytic_base` key whose uploads could not be shared: their
    /// placements were not recorded (more than one arena, or curve uploads
    /// split), so no slot can copy them. Views freezing layers over that base
    /// build their own uploads instead of building the base's again every
    /// frame.
    pub(in crate::scene) analytic_base_unshared: Option<u64>,
    /// Those copies, keyed like a slot's `analytic_key`: one copy depends only
    /// on the base and the objects hidden, so views hiding the same objects
    /// draw the copy the first of them made, whatever their scale. Only the
    /// slots drawing a copy keep it.
    pub(in crate::scene) hidden_placements: rustc_hash::FxHashMap<u64, HiddenPlacements>,
    /// The glyph atlas every slot draws text with, and the revision of the
    /// CPU atlas it holds (`share_text_atlas`).
    pub(in crate::scene) text_atlas: Option<(u64, std::sync::Arc<text_gpu::TextAtlasGpu>)>,
    /// Overlay parts several views draw alike, keyed by their content: a
    /// sheet of viewports at one scale holds one copy of each. Only the slots
    /// drawing a part keep it: releasing them frees it at once, as it frees
    /// a view's own overlay.
    pub(in crate::scene) shared_overlays: rustc_hash::FxHashMap<u64, std::sync::Weak<SharedOverlayGpu>>,
    /// The chunks of plain points every slot draws from.
    pub(in crate::scene) point_buffers: point_gpu::PointBuffers,
    /// Shared resident batches, keyed by wire content identity.
    pub wire_buffer_cache: rustc_hash::FxHashMap<
        u64,
        (
            std::sync::Arc<Vec<WireGpu>>,
            std::sync::Arc<Vec<BlockWireGpu>>,
            std::sync::Arc<rustc_hash::FxHashMap<u64, Vec<u32>>>,
            std::sync::Arc<Vec<CircleGpu>>,
            std::sync::Arc<Vec<EllipseGpu>>,
        ),
    >,
    /// Arenas built ahead on a worker (see [`ArenaPool`]).
    pub arena_pool: ArenaPool,
    /// Builds the views' levels of detail off the render path.
    pub wire_lod: wire_lod::LevelPool,
    /// New slots make their mesh depth copyable
    /// ([`Self::enable_mesh_depth_copy`]).
    mesh_depth_copy: bool,
}

/// Wire content a viewport will draw before long (a sheet prepared after the
/// drawing opened), whose GPU arena is built ahead on a worker.
pub struct ArenaPrewarmRequest {
    /// The viewport's `wire_content_id` for this content.
    pub content_id: u64,
    pub depth_generation: u64,
    pub wires: std::sync::Arc<Vec<crate::scene::WireModel>>,
    pub depths: std::sync::Arc<crate::scene::slot_table::DrawDepthMap>,
    /// The drawing's 3D faces, drawn apart from these wires (as the view
    /// splits them off before building the arena).
    pub face3d: std::sync::Arc<rustc_hash::FxHashSet<u64>>,
}

#[cfg(not(target_arch = "wasm32"))]
static ARENA_PREWARM_REQUESTS: std::sync::Mutex<Vec<ArenaPrewarmRequest>> =
    std::sync::Mutex::new(Vec::new());

/// Ask the renderer to build `request`'s arena ahead (see [`ArenaPool`]).
pub fn request_arena_prewarm(request: ArenaPrewarmRequest) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(mut requests) = ARENA_PREWARM_REQUESTS.lock() {
        requests.push(request);
        // Only the latest few: each one is a full copy of a model on the GPU.
        let excess = requests.len().saturating_sub(ArenaPool::KEPT);
        requests.drain(..excess);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = request;
}

/// Wire arenas built on a worker for content no viewport has drawn yet. The
/// first frame of a sheet used to build each one on the render thread
/// (~180 ms for a large model); a slot that finds its exact content here,
/// under the same draw-depth generation, takes it instead.
#[derive(Default)]
pub struct ArenaPool {
    #[allow(clippy::type_complexity)]
    ready: std::sync::Arc<
        std::sync::Mutex<Vec<(u64, u64, iced::time::Instant, wire_arena::PersistentWireArena)>>,
    >,
    pending: rustc_hash::FxHashSet<(u64, u64)>,
}

impl ArenaPool {
    #[cfg(not(target_arch = "wasm32"))]
    const KEPT: usize = 2;
    /// An arena nobody took by then is let go.
    const LIFETIME: std::time::Duration = std::time::Duration::from_secs(120);

    /// Start the arenas asked for since the last frame.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, const_bgl: Option<&wgpu::BindGroupLayout>) {
        let requests = match ARENA_PREWARM_REQUESTS.lock() {
            Ok(mut requests) if !requests.is_empty() => std::mem::take(&mut *requests),
            _ => return,
        };
        // The packed (WebGL-style) arena is not built ahead.
        let Some(const_bgl) = const_bgl else {
            return;
        };
        for request in requests {
            let key = (request.content_id, request.depth_generation);
            if !self.pending.insert(key) {
                continue;
            }
            let (device, queue, const_bgl) = (device.clone(), queue.clone(), const_bgl.clone());
            let ready = std::sync::Arc::clone(&self.ready);
            let spawned = std::thread::Builder::new().name("ocs-arena-prewarm".into()).spawn(move || {
                let started = iced::time::Instant::now();
                // The wires the view draws in the arena: without the 3D faces
                // (`split_face3d_wires_with_handles` in the view's build).
                let others = (!request.face3d.is_empty()
                    && request.wires.iter().any(|wire| {
                        wire.name.parse::<u64>().ok().is_some_and(|value| request.face3d.contains(&value))
                    }))
                .then(|| crate::scene::view::render::split_face3d_wires_with_handles(&request.wires, &request.face3d).1);
                let source = others.as_deref().unwrap_or(&request.wires);
                let (regular, _mesh) = wire_arena::split_wires(source);
                let arena = wire_arena::PersistentWireArena::build(
                    &device,
                    &queue,
                    &regular,
                    &request.depths,
                    Some(&const_bgl),
                    false,
                );
                if crate::perf::enabled() {
                    crate::perf_record!(
                        "[perf] arena-prewarm built {:.1}ms content={} ok={}",
                        started.elapsed().as_secs_f64() * 1000.0,
                        key.0,
                        arena.is_some()
                    );
                }
                if let (Some(arena), Ok(mut ready)) = (arena, ready.lock()) {
                    ready.push((key.0, key.1, iced::time::Instant::now(), arena));
                    let excess = ready.len().saturating_sub(Self::KEPT);
                    ready.drain(..excess);
                }
            });
            if spawned.is_err() {
                self.pending.remove(&key);
            }
        }
    }

    /// The arena built ahead for exactly this content, if there is one.
    pub fn take(&mut self, content_id: u64, depth_generation: u64) -> Option<wire_arena::PersistentWireArena> {
        let mut ready = self.ready.lock().ok()?;
        ready.retain(|(_, _, built, _)| built.elapsed() < Self::LIFETIME);
        let position = ready
            .iter()
            .position(|(content, depth, _, _)| *content == content_id && *depth == depth_generation)?;
        self.pending.remove(&(content_id, depth_generation));
        let (_, _, _, arena) = ready.remove(position);
        if crate::perf::enabled() {
            crate::perf_record!("[perf] arena-prewarm taken content={content_id}");
        }
        Some(arena)
    }
}

/// [`Pipeline::analytic_copy`].
pub struct AnalyticCopy {
    blocks: std::sync::Arc<Vec<BlockWireGpu>>,
    circles: std::sync::Arc<Vec<CircleGpu>>,
    ellipses: std::sync::Arc<Vec<EllipseGpu>>,
    by_handle: rustc_hash::FxHashMap<document::Handle, analytic_slots::HandleSlots>,
    block_buffers: Vec<wgpu::Buffer>,
    shapes: Vec<Vec<[f32; 3]>>,
    depth_generation: u64,
    contributors: wire_arena::ContributorSet,
    partition_depth_generation: u64,
}

impl AnalyticCopy {
    /// GPU copies of these uploads' placements, drawing the same geometry.
    pub fn duplicate(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<AnalyticCopy> {
        duplicate_analytic(
            device,
            queue,
            AnalyticSource {
                blocks: &self.blocks,
                circles: &self.circles,
                ellipses: &self.ellipses,
                by_handle: &self.by_handle,
                block_buffers: &self.block_buffers,
                shapes: &self.shapes,
                depth_generation: self.depth_generation,
                contributors: &self.contributors,
                partition_depth_generation: self.partition_depth_generation,
            },
        )
    }

    /// The uploads themselves, for a slot that draws them unchanged.
    pub fn lists(
        &self,
    ) -> (
        std::sync::Arc<Vec<BlockWireGpu>>,
        std::sync::Arc<Vec<CircleGpu>>,
        std::sync::Arc<Vec<EllipseGpu>>,
        wire_arena::ContributorSet,
        u64,
    ) {
        (
            std::sync::Arc::clone(&self.blocks),
            std::sync::Arc::clone(&self.circles),
            std::sync::Arc::clone(&self.ellipses),
            self.contributors.clone(),
            self.partition_depth_generation,
        )
    }
}

/// What [`duplicate_analytic`] copies: a slot's analytical uploads and where
/// their placements were recorded.
struct AnalyticSource<'a> {
    blocks: &'a [BlockWireGpu],
    circles: &'a [CircleGpu],
    ellipses: &'a [EllipseGpu],
    by_handle: &'a rustc_hash::FxHashMap<document::Handle, analytic_slots::HandleSlots>,
    block_buffers: &'a [wgpu::Buffer],
    shapes: &'a [Vec<[f32; 3]>],
    depth_generation: u64,
    contributors: &'a wire_arena::ContributorSet,
    partition_depth_generation: u64,
}

/// A view's copy of the base's block, circle and ellipse placements with the
/// objects it hides left out, held weakly by the pipeline for the other views
/// hiding the same objects (`MultiPipeline::hidden_placements`).
pub(in crate::scene) struct HiddenPlacements {
    blocks: std::sync::Weak<Vec<BlockWireGpu>>,
    circles: std::sync::Weak<Vec<CircleGpu>>,
    ellipses: std::sync::Weak<Vec<EllipseGpu>>,
    contributors: wire_arena::ContributorSet,
    partition_depth_generation: u64,
}

impl HiddenPlacements {
    /// The copy `slot` draws.
    pub(in crate::scene) fn of(slot: &Pipeline) -> Self {
        Self {
            blocks: std::sync::Arc::downgrade(&slot.gpu_block_wires),
            circles: std::sync::Arc::downgrade(&slot.gpu_circles),
            ellipses: std::sync::Arc::downgrade(&slot.gpu_ellipses),
            contributors: slot.partition_contributors.clone(),
            partition_depth_generation: slot.partition_depth_generation,
        }
    }

    /// The copy while a slot still draws it.
    #[allow(clippy::type_complexity)]
    pub(in crate::scene) fn upgrade(
        &self,
    ) -> Option<(
        std::sync::Arc<Vec<BlockWireGpu>>,
        std::sync::Arc<Vec<CircleGpu>>,
        std::sync::Arc<Vec<EllipseGpu>>,
        wire_arena::ContributorSet,
        u64,
    )> {
        Some((
            self.blocks.upgrade()?,
            self.circles.upgrade()?,
            self.ellipses.upgrade()?,
            self.contributors.clone(),
            self.partition_depth_generation,
        ))
    }
}

/// GPU copies of `source`'s instance buffers, with its recorded slots pointed
/// at the copies. The block geometry and constants stay shared.
fn duplicate_analytic(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: AnalyticSource<'_>,
) -> Option<AnalyticCopy> {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("analytic.duplicate"),
    });
    let mut copies: rustc_hash::FxHashMap<wgpu::Buffer, wgpu::Buffer> = rustc_hash::FxHashMap::default();
    let mut copy = |buf: &wgpu::Buffer| -> Option<wgpu::Buffer> {
        if let Some(done) = copies.get(buf) {
            return Some(done.clone());
        }
        if !buf.usage().contains(wgpu::BufferUsages::COPY_SRC) {
            return None;
        }
        let new = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("analytic.copy"),
            size: buf.size(),
            usage: buf.usage(),
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(buf, 0, &new, 0, buf.size());
        copies.insert(buf.clone(), new.clone());
        Some(new)
    };
    let mut arenas: rustc_hash::FxHashMap<usize, std::sync::Arc<wire_gpu::BlockArena>> =
        rustc_hash::FxHashMap::default();
    let mut blocks = Vec::with_capacity(source.blocks.len());
    for gpu in source.blocks.iter() {
        let key = std::sync::Arc::as_ptr(&gpu.arena) as usize;
        let arena = match arenas.get(&key) {
            Some(arena) => std::sync::Arc::clone(arena),
            None => {
                let instance_buffer = copy(&gpu.arena.instance_buffer)?;
                let runs = gpu.arena.runs.as_ref();
                let arena = std::sync::Arc::new(wire_gpu::BlockArena {
                    vertex_buffer: gpu.arena.vertex_buffer.clone(),
                    runs: runs.map(|runs| runs.with_placements(device, &instance_buffer)),
                    instance_buffer,
                    bind_group: std::sync::Arc::clone(&gpu.arena.bind_group),
                    bytes: gpu.arena.bytes,
                    // Same records, own placements: the same levels.
                    lod: gpu.arena.lod.clone(),
                    draw_bounds: None,
                });
                arenas.insert(key, std::sync::Arc::clone(&arena));
                arena
            }
        };
        blocks.push(BlockWireGpu { arena, ..gpu.clone() });
    }
    let circles = source
        .circles
        .iter()
        .map(|gpu| {
            Some(CircleGpu {
                instance_buffer: copy(&gpu.instance_buffer)?,
                instance_count: gpu.instance_count,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let ellipses = source
        .ellipses
        .iter()
        .map(|gpu| {
            Some(EllipseGpu {
                instance_buffer: copy(&gpu.instance_buffer)?,
                instance_count: gpu.instance_count,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let block_buffers = source
        .block_buffers
        .iter()
        .map(&mut copy)
        .collect::<Option<Vec<_>>>()?;
    queue.submit([encoder.finish()]);
    Some(AnalyticCopy {
        blocks: std::sync::Arc::new(blocks),
        circles: std::sync::Arc::new(circles),
        ellipses: std::sync::Arc::new(ellipses),
        by_handle: source.by_handle.clone(),
        block_buffers,
        shapes: source.shapes.to_vec(),
        depth_generation: source.depth_generation,
        contributors: source.contributors.clone(),
        partition_depth_generation: source.partition_depth_generation,
    })
}

/// Another slot's wire arena, drawn by a slot that shows the same content
/// (see `slot_and_owner` in the view's prepare).
#[derive(Clone, Copy)]
pub struct LentArena<'a> {
    pub arena: &'a wire_arena::PersistentWireArena,
    pub content_id: u64,
    pub depth_generation: u64,
}

impl MultiPipeline {
    /// Grow slot storage without disturbing sibling shader widgets.
    pub fn ensure_len(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, n: usize) {
        let n = n.max(1);
        while self.inners.len() < n {
            let started = crate::perf::enabled().then(iced::time::Instant::now);
            let mut inner = Pipeline::new(device, queue, self.format);
            inner.mesh_depth_copy = self.mesh_depth_copy;
            self.inners.push(inner);
            self.slot_last_used.push(0);
            self.slot_last_off_canvas.push(0);
            self.slot_drawn_epoch.push(u64::MAX);
            if let Some(started) = started {
                crate::perf_record!(
                    "[perf] pipeline-slot-new {:.1}ms slots={}",
                    started.elapsed().as_secs_f64() * 1000.0,
                    self.inners.len()
                );
            }
        }
    }

    /// The moment levels of detail are drawn and judged at in this frame
    /// (after [`Self::resolve_slots`] counted it).
    pub(crate) fn lod_now(&self) -> wire_lod::Now {
        wire_lod::Now::at_frame(self.slot_clock)
    }

    /// Let go of the levels of detail off the screen in frame `now` and not
    /// drawn for `idle` milliseconds (0: every one off the screen), in every
    /// slot's base and block arenas. A slot drawn neither in this frame nor
    /// the one before (other widgets may still draw theirs in this frame)
    /// then forgets the ranges and levels it held over them, so that the
    /// memory of a level let go (or put out to make room) is freed; it culls
    /// and chooses again before it draws. Whether any went.
    pub(crate) fn shed_lod_levels(
        &mut self,
        now: wire_lod::Now,
        idle: u64,
        reserved: &[usize],
    ) -> bool {
        // Idle levels a slot that keeps its frame shows stay: a window not
        // drawn for a while (another window drew the frames) shows them on
        // its next frame. Memory pressure (no idle time) lets them go too.
        let retained: rustc_hash::FxHashSet<u64> = if idle == 0 {
            Default::default()
        } else {
            self.inners
                .iter()
                .filter(|inner| !inner.targets_released)
                .flat_map(|inner| inner.block_lod.chosen_ids())
                .collect()
        };
        let mut shed = false;
        for inner in &mut self.inners {
            if let Some(arena) = inner.wire_arena.as_mut() {
                shed |= arena.shed_levels(now, idle, &retained);
            }
            for lod in wire_lod::block_lods(&inner.gpu_block_wires) {
                shed |= lod.shed(now, idle, &retained);
            }
            if inner.overlay_blocks.use_lod {
                for lod in wire_lod::block_lods(&inner.gpu_overlay_block_wires) {
                    shed |= lod.shed(now, idle, &retained);
                }
            }
        }
        if shed {
            let clock = self.slot_clock;
            for (index, inner) in self.inners.iter_mut().enumerate() {
                let idle_frames = clock.saturating_sub(self.slot_last_used[index]);
                if !reserved.contains(&index) && idle_frames >= URGENT_IDLE_FRAMES {
                    inner.forget_level_ranges();
                }
            }
        }
        shed
    }

    /// Before `slot` allocates render targets for `size`, hand it those of a
    /// slot of the same scene that holds them at that size and that no
    /// widget has drawn this frame: the layout just left. Its slot would give
    /// them back two frames later ([`TARGETS_IDLE_FRAMES`]); until then a
    /// return to a sheet held a full-window set twice (~160 MiB each).
    pub(in crate::scene) fn adopt_idle_targets(
        &mut self,
        device: &wgpu::Device,
        slot: usize,
        size: Size<u32>,
        owner: &std::sync::Weak<()>,
    ) {
        let want = Pipeline::target_alloc_size(device, size);
        let recipient = &self.inners[slot];
        // Only sizes worth moving: the smallest are what a parked slot holds.
        if recipient.alloc_size == want || want.width.max(want.height) <= 128 {
            return;
        }
        let now = self.slot_clock;
        let format = recipient.surface_format;
        let donor = self.inners.iter().enumerate().position(|(index, inner)| {
            index != slot
                && self.slot_last_used[index] < now
                && inner.alloc_size == want
                && inner.surface_format == format
                && inner.slot_owner.ptr_eq(owner)
        });
        if let Some(donor) = donor {
            let (recipient, donor) = if slot < donor {
                let (low, high) = self.inners.split_at_mut(donor);
                (&mut low[slot], &mut high[0])
            } else {
                let (low, high) = self.inners.split_at_mut(slot);
                (&mut high[0], &mut low[donor])
            };
            recipient.adopt_render_targets(donor, device);
        }
    }

    /// Preserve viewport slots across frames; recycle only cold slots above the limit.
    pub fn resolve_slots(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instance_ids: &[u64],
    ) -> Vec<usize> {
        const SOFT_LIMIT: usize = 32;
        const HOT_WINDOW: u64 = 8;

        if self
            .frame_rendered
            .swap(false, std::sync::atomic::Ordering::Relaxed)
            || self.slot_clock == 0
        {
            self.slot_clock = self.slot_clock.wrapping_add(1).max(1);
        }
        let now = self.slot_clock;
        let reserved: rustc_hash::FxHashSet<u64> = instance_ids.iter().copied().collect();
        // `inner.slot_id` is updated later in `prepare`, after this whole
        // method returns. Without a per-call claim set, two new viewports in
        // the same primitive both see the freshly-grown slot as `MAX` and get
        // assigned to it. Paper then blits the final occupant's resolve texture
        // once as the full sheet and again as the floating viewport.
        let mut claimed: rustc_hash::FxHashSet<usize> = rustc_hash::FxHashSet::default();
        let mut slots = Vec::with_capacity(instance_ids.len());

        for &instance_id in instance_ids {
            let existing = self
                .slot_by_instance
                .get(&instance_id)
                .copied()
                .filter(|slot| !claimed.contains(slot));
            let slot = if let Some(slot) = existing {
                slot
            } else {
                self.slot_by_instance.remove(&instance_id);
                let vacant = self
                    .inners
                    .iter()
                    .enumerate()
                    .find(|(slot, inner)| !claimed.contains(slot) && inner.slot_id == u64::MAX)
                    .map(|(slot, _)| slot);
                let recyclable = vacant.or_else(|| {
                    (self.inners.len() >= SOFT_LIMIT)
                        .then(|| {
                            self.inners
                                .iter()
                                .enumerate()
                                .filter(|(slot, _)| !claimed.contains(slot))
                                .filter(|(_, inner)| !reserved.contains(&inner.slot_id))
                                .filter(|(slot, _)| {
                                    now.saturating_sub(self.slot_last_used[*slot]) > HOT_WINDOW
                                })
                                .min_by_key(|(slot, _)| self.slot_last_used[*slot])
                                .map(|(slot, _)| slot)
                        })
                        .flatten()
                });
                let slot = recyclable.unwrap_or_else(|| {
                    let slot = self.inners.len();
                    self.ensure_len(device, queue, slot + 1);
                    slot
                });
                let old_id = self.inners[slot].slot_id;
                if old_id != u64::MAX {
                    self.slot_by_instance.remove(&old_id);
                }
                self.slot_by_instance.insert(instance_id, slot);
                slot
            };
            claimed.insert(slot);
            self.slot_last_used[slot] = now;
            slots.push(slot);
        }
        slots
    }

    /// The slots this frame draws, at the scene's `geometry_epoch`, and the
    /// viewports of the layout on screen that it leaves off the canvas: their
    /// slots keep their uploads while the device is healthy (see
    /// [`Self::release_idle_slots`]), as long as the drawing has not changed
    /// since they were drawn. After an edit, whose changes they would rebuild
    /// when they come back anyway, they go as before. A viewport never drawn
    /// has no slot.
    pub fn note_off_canvas(&mut self, drawn: &[usize], instance_ids: &[u64], geometry_epoch: u64) {
        for &slot in drawn {
            self.slot_drawn_epoch[slot] = geometry_epoch;
        }
        for id in instance_ids {
            if let Some(&slot) = self.slot_by_instance.get(id) {
                if self.slot_drawn_epoch[slot] == geometry_epoch {
                    self.slot_last_off_canvas[slot] = self.slot_clock;
                }
            }
        }
    }
}

/// Send wgpu's uncaptured validation errors to stderr instead of the default
/// handler, which panics — and inside iced's main-thread redraw that panic
/// aborts the process, taking the user's unsaved work with it (#358). A bad
/// frame must degrade, not end the session.
///
/// The handler slot is per-device and single: this also catches iced's own draw
/// errors, and nothing else can report them, so it must stay loud enough to be
/// noticed. A validation error normally repeats on every frame, though, so a
/// plain print would flood stderr at refresh rate and bury the first (most
/// useful) message. Log the 1st, 2nd, 4th, 8th … occurrence instead: the error
/// is never hidden, the count shows it is ongoing, and the output stays finite.
///
/// Installed from `MultiPipeline::new`, which runs once per device — NOT from
/// `Pipeline::new`, which runs again for every pane `ensure_len` adds. If iced
/// ever rebuilds the device it builds a new `MultiPipeline` too, so the fresh
/// device is covered (and the throttle restarts with it).
static GPU_ERRORS_SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many uncaptured device errors have been reported since this device was
/// created.
///
/// Callers snapshot it around an allocation to find out whether what they just
/// built is usable. Best effort: wgpu surfaces some errors asynchronously, so a
/// move means "something failed", while no move is not proof that nothing did.
/// That is the right asymmetry here — the cost of believing a bad buffer is a
/// frozen viewport, the cost of rebuilding a good one is a frame.
pub fn gpu_errors_seen() -> usize {
    GPU_ERRORS_SEEN.load(std::sync::atomic::Ordering::Relaxed)
}

fn install_gpu_error_handler(device: &wgpu::Device) {
    use std::sync::atomic::Ordering;
    GPU_ERRORS_SEEN.store(0, Ordering::Relaxed);
    device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| {
        let n = GPU_ERRORS_SEEN.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            eprintln!("[gpu] uncaptured wgpu error #{n} (frame degraded, session kept alive): {e}");
        }
    }));
}

/// The adapter wgpu ended up drawing on.
///
/// iced chooses it and names it only under `RUST_LOG`, so a fallback to a
/// software rasterizer used to be invisible: an NVIDIA userspace update
/// applied without a reboot left the Vulkan ICD unable to talk to the loaded
/// kernel module, wgpu quietly took Mesa's `llvmpipe`, and a day of pan/zoom
/// on the CPU read as a regression in the drawing code. `record_gpu_adapter`
/// now reports one `[gpu] adapter:` line per device and keeps a copy for the
/// app, which turns it into a [`GpuStatus`] the user can see.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuAdapter {
    pub name: String,
    pub backend: wgpu::Backend,
    pub device_type: wgpu::DeviceType,
}

impl GpuAdapter {
    /// A software rasterizer: every frame is drawn by the CPU, which on a
    /// large drawing is the difference between interactive and unusable.
    ///
    /// `DeviceType::Cpu` is what Vulkan says for llvmpipe, DX12 for WARP and
    /// GL for anything whose renderer string gives it away. WebGPU never says
    /// it — wgpu reports every browser adapter as `Other` (gfx-rs/wgpu#8819)
    /// — so the names browsers give their fallbacks are matched as well, the
    /// same way wgpu's own GL backend classifies them.
    pub fn is_software(&self) -> bool {
        if self.device_type == wgpu::DeviceType::Cpu {
            return true;
        }
        let name = self.name.to_ascii_lowercase();
        SOFTWARE_RASTERIZER_NAMES
            .iter()
            .any(|marker| name.contains(marker))
    }
}

/// Renderer names that mean "no GPU", lower-cased: Mesa's llvmpipe (also
/// exposed as lavapipe under Vulkan), Google's SwiftShader (Chrome's WebGL /
/// WebGPU fallback), and Microsoft's WARP, which DXGI names as a driver.
const SOFTWARE_RASTERIZER_NAMES: [&str; 5] = [
    "llvmpipe",
    "lavapipe",
    "softpipe",
    "swiftshader",
    "microsoft basic render",
];

/// What is drawing the scene, as far as the app can tell.
#[derive(Debug, Clone, PartialEq)]
pub enum GpuStatus {
    /// No scene frame has completed yet, so nothing is known.
    Unknown,
    /// A GPU, through wgpu. The normal case; nothing to say.
    Hardware(GpuAdapter),
    /// A CPU rasterizer, through wgpu — llvmpipe, WARP, SwiftShader. Every
    /// frame works, slowly, and the driver that should be here is not.
    Software(GpuAdapter),
    /// wgpu found no adapter at all. iced then draws the interface with
    /// tiny-skia and drops the scene primitive with a `log::warn!` nobody
    /// sees, so the viewport stays blank while everything else works.
    NoRenderer,
}

impl GpuStatus {
    /// True when the user should be told: the scene is slow or missing.
    pub fn is_degraded(&self) -> bool {
        matches!(self, Self::Software(_) | Self::NoRenderer)
    }

    /// A stable name for "this situation", so the popup can be silenced for
    /// one adapter without silencing the next one.
    pub fn identity(&self) -> Option<String> {
        match self {
            Self::Software(adapter) => Some(format!("software:{}", adapter.name)),
            Self::NoRenderer => Some("no-renderer".to_string()),
            Self::Unknown | Self::Hardware(_) => None,
        }
    }
}

/// The adapter of the most recently created device.
static GPU_ADAPTER: std::sync::Mutex<Option<GpuAdapter>> = std::sync::Mutex::new(None);

/// The drawing device's adapter name and driver, for Options › Graphics
/// where no start-up probe named them (Android runs none).
static GPU_DEVICE_TEXT: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

pub fn gpu_device_text() -> Option<(String, String)> {
    GPU_DEVICE_TEXT.lock().ok().and_then(|slot| slot.clone())
}

/// Check without constructing the drawing pipeline on an empty Start tab.
pub fn viewport_pipeline_initialized() -> bool {
    GPU_ADAPTER.lock().is_ok_and(|slot| slot.is_some())
}

/// How many times the viewport has asked the scene for a primitive. Counted
/// in `ViewportPane::draw`, which every renderer calls; only wgpu goes on to
/// `prepare` and build a device. Draws without a device are therefore the
/// evidence that the scene is being dropped.
static SCENE_DRAWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Draws the viewport may request before a still-missing device counts as
/// `NoRenderer`. Under wgpu the device exists before the first draw's frame
/// ends, so one would do; the margin covers a frame that was drawn but never
/// presented (an outdated surface, an occluded window).
const SCENE_DRAWS_BEFORE_NO_RENDERER: u32 = 3;

/// How long after the first draw a still-missing device may count as
/// `NoRenderer`. A drawing opened from the command line (`--new`,
/// `--script`) is drawn while the window is still coming up, and on macOS
/// those draws can outnumber the margin above before a frame is presented.
const NO_RENDERER_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// When the viewport was first drawn.
static FIRST_SCENE_DRAW: std::sync::OnceLock<iced::time::Instant> = std::sync::OnceLock::new();

/// Set once enough draws over enough time went by without a device.
static NO_RENDERER_DUE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Bumped whenever the verdict of [`gpu_status`] can have changed: a device
/// was created, or the draw count reached its threshold. The app compares it
/// against what it last saw, so the per-message check is one atomic load.
static GPU_STATUS_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Called by the viewport's `shader::Program::draw`, whichever renderer runs it.
pub fn note_scene_draw() {
    use std::sync::atomic::Ordering;
    let draws = SCENE_DRAWS.fetch_add(1, Ordering::Relaxed) + 1;
    let first = *FIRST_SCENE_DRAW.get_or_init(iced::time::Instant::now);
    if draws >= SCENE_DRAWS_BEFORE_NO_RENDERER
        && first.elapsed() >= NO_RENDERER_GRACE
        && !NO_RENDERER_DUE.swap(true, Ordering::Relaxed)
    {
        GPU_STATUS_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// One line for whoever reads logs: stderr natively, the browser console on
/// the web, where wasm has no stderr to write to.
pub fn report_gpu_line(line: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(line));
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{line}");
}

fn record_gpu_adapter(device: &wgpu::Device) {
    let info = device.adapter_info();
    report_gpu_line(&format!(
        "[gpu] adapter: {} ({:?}, {:?}, driver: {} {})",
        info.name, info.backend, info.device_type, info.driver, info.driver_info
    ));
    if let Ok(mut slot) = GPU_DEVICE_TEXT.lock() {
        *slot = Some((info.name.clone(), format!("{} {}", info.driver, info.driver_info)));
    }
    let adapter = GpuAdapter {
        name: info.name,
        backend: info.backend,
        device_type: info.device_type,
    };
    if let Ok(mut slot) = GPU_ADAPTER.lock() {
        *slot = Some(adapter);
    }
    GPU_STATUS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The verdict from what has been recorded so far. Pure, so it can be tested
/// without a device: `adapter` is the last device's adapter,
/// `no_renderer_due` whether the viewport went undrawn for long enough.
fn gpu_status_from(adapter: Option<GpuAdapter>, no_renderer_due: bool) -> GpuStatus {
    match adapter {
        Some(adapter) if adapter.is_software() => GpuStatus::Software(adapter),
        Some(adapter) => GpuStatus::Hardware(adapter),
        None if no_renderer_due => GpuStatus::NoRenderer,
        None => GpuStatus::Unknown,
    }
}

/// The current verdict.
pub fn gpu_status() -> GpuStatus {
    let adapter = GPU_ADAPTER.lock().ok().and_then(|slot| slot.clone());
    gpu_status_from(
        adapter,
        NO_RENDERER_DUE.load(std::sync::atomic::Ordering::Relaxed),
    )
}

/// The verdict, but only when it may have moved since `seen` — the app calls
/// this after every message, and almost every call is one atomic load.
pub fn gpu_status_if_changed(seen: &mut u64) -> Option<GpuStatus> {
    let generation = GPU_STATUS_GENERATION.load(std::sync::atomic::Ordering::Relaxed);
    if generation == *seen {
        return None;
    }
    *seen = generation;
    Some(gpu_status())
}

#[cfg(test)]
mod gpu_status_tests;

impl MultiPipeline {
    /// Construct a headless off-screen pipeline without mutating global GUI
    /// adapter status or installing a process-wide GPU error counter handler.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_headless(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            block_geometry: Default::default(),
            previous_overlay: Default::default(),
            inners: vec![Pipeline::new(device, queue, format)],
            format,
            slot_by_instance: rustc_hash::FxHashMap::default(),
            slot_last_used: vec![0],
            slot_last_off_canvas: vec![0],
            slot_drawn_epoch: vec![u64::MAX],
            kept_idle_slots: Vec::new(),
            last_model: None,
            last_viewport: None,
            deferred_view: None,
            slot_clock: 0,
            frame_rendered: std::sync::atomic::AtomicBool::new(false),
            pending_frame_memory: std::sync::atomic::AtomicU64::new(0),
            draw_faults: Default::default(),
            gpu_error_epoch: 0,
            gpu_error_streak: 0,
            gpu_clean_frames: 0,
            mesh_batch_cache: Default::default(),
            point_buffers: Default::default(),
            wire_buffer_cache: rustc_hash::FxHashMap::default(),
            shared_overlays: rustc_hash::FxHashMap::default(),
            hidden_placements: rustc_hash::FxHashMap::default(),
            text_atlas: None,
            analytic_base: None,
            analytic_base_unshared: None,
            arena_pool: ArenaPool::default(),
            wire_lod: wire_lod::LevelPool::default(),
            mesh_depth_copy: false,
        }
    }
}

impl iced::widget::shader::Pipeline for MultiPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        install_gpu_error_handler(device);
        init_msaa_samples(device);
        record_gpu_adapter(device);
        #[cfg(not(target_arch = "wasm32"))]
        warm::take(device);
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let first = Pipeline::new(device, queue, format);
        // Seconds on DX12 when nothing was built ahead (#6365).
        crate::perf_record_diagnostic!("[perf] gpu-pipelines {:.1}ms", crate::perf::elapsed_ms(started));
        Self {
            block_geometry: Default::default(),
            previous_overlay: Default::default(),
            inners: vec![first],
            format,
            slot_by_instance: rustc_hash::FxHashMap::default(),
            slot_last_used: vec![0],
            slot_last_off_canvas: vec![0],
            slot_drawn_epoch: vec![u64::MAX],
            kept_idle_slots: Vec::new(),
            last_model: None,
            last_viewport: None,
            deferred_view: None,
            slot_clock: 0,
            frame_rendered: std::sync::atomic::AtomicBool::new(false),
            pending_frame_memory: std::sync::atomic::AtomicU64::new(0),
            draw_faults: Default::default(),
            gpu_error_epoch: gpu_errors_seen(),
            gpu_error_streak: 0,
            gpu_clean_frames: 0,
            mesh_batch_cache: Default::default(),
            point_buffers: Default::default(),
            wire_buffer_cache: rustc_hash::FxHashMap::default(),
            shared_overlays: rustc_hash::FxHashMap::default(),
            hidden_placements: rustc_hash::FxHashMap::default(),
            text_atlas: None,
            analytic_base: None,
            analytic_base_unshared: None,
            arena_pool: ArenaPool::default(),
            wire_lod: wire_lod::LevelPool::default(),
            mesh_depth_copy: false,
        }
    }
}

#[cfg(test)]
mod mesh_highlight_draw_tests;

#[cfg(test)]
mod highlight_classification_tests;

/// Whether analytical blocks, circles and ellipses are patched in place on an
/// edit (`OCS_ANALYTIC_PATCH=0` turns it off).
pub fn analytic_patch_enabled() -> bool {
    analytic_slots::enabled()
}

/// Draw block fills that share their buffers, binding a vertex buffer only
/// when it changes.
fn draw_block_face3d_chunks<'a>(
    pass: &mut wgpu::RenderPass<'_>,
    chunks: impl Iterator<Item = &'a face3d_gpu::BlockFace3DChunk>,
) {
    let mut bound: Option<&wgpu::Buffer> = None;
    for c in chunks {
        if bound != Some(&c.vertex_buffer) {
            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
            bound = Some(&c.vertex_buffer);
        }
        pass.set_vertex_buffer(1, c.instance_slice());
        pass.draw(c.vertices(), 0..c.instance_count);
    }
}

#[cfg(test)]
mod msaa_sample_tests;

#[cfg(test)]
mod depth_limit_tests {
    #[test]
    fn round_up_tex_clamps_to_device_limit_without_overflow() {
        assert_eq!(super::round_up_tex(1, 8192), 128);
        assert_eq!(super::round_up_tex(129, 8192), 256);
        assert_eq!(super::round_up_tex(8192, 8192), 8192);
        assert_eq!(super::round_up_tex(9000, 8192), 8192);
        assert_eq!(super::round_up_tex(u32::MAX, 8192), 8192);
    }
}


/// GPU objects built once per device: every viewport slot builds the same
/// ~40 shaders and their pipelines, which took ~85 ms for each new viewport
/// on its first frame. They are immutable, so slots share them. The key is
/// the whole descriptor as `Debug` prints it, GPU objects in it by their id;
/// only the current device's objects are kept, another device replaces them.
#[derive(Default)]
struct SharedGpuObjects {
    shaders: rustc_hash::FxHashMap<u64, wgpu::ShaderModule>,
    bind_group_layouts: rustc_hash::FxHashMap<u64, wgpu::BindGroupLayout>,
    pipeline_layouts: rustc_hash::FxHashMap<u64, wgpu::PipelineLayout>,
    render_pipelines: rustc_hash::FxHashMap<u64, wgpu::RenderPipeline>,
}

impl SharedGpuObjects {
    #[cfg(not(target_arch = "wasm32"))]
    fn add(&mut self, other: Self) {
        self.shaders.extend(other.shaders);
        self.bind_group_layouts.extend(other.bind_group_layouts);
        self.pipeline_layouts.extend(other.pipeline_layouts);
        self.render_pipelines.extend(other.render_pipelines);
    }
}

// Per thread: GPU objects are made on the render thread, and on the web a
// device cannot cross threads at all. What `warm` builds ahead on a worker is
// moved here.
thread_local! {
    static SHARED_GPU_OBJECTS: std::cell::RefCell<Option<(wgpu::Device, SharedGpuObjects)>> =
        const { std::cell::RefCell::new(None) };
}

fn with_shared_gpu_objects<T>(
    device: &wgpu::Device,
    key: &dyn std::fmt::Debug,
    pick: impl Fn(&mut SharedGpuObjects) -> &mut rustc_hash::FxHashMap<u64, T>,
    create: impl FnOnce() -> T,
) -> T
where
    T: Clone,
{
    use std::hash::Hasher;
    // Kill-switch: `OCS_NO_SHARED_GPU` builds every object afresh, to tell a
    // fault of the sharing from one of the objects.
    static DISABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *DISABLED.get_or_init(|| std::env::var_os("OCS_NO_SHARED_GPU").is_some()) {
        return create();
    }
    let mut hasher = rustc_hash::FxHasher::default();
    {
        use std::fmt::Write;
        struct Feed<'a>(&'a mut rustc_hash::FxHasher);
        impl Write for Feed<'_> {
            fn write_str(&mut self, text: &str) -> std::fmt::Result {
                self.0.write(text.as_bytes());
                Ok(())
            }
        }
        let _ = write!(Feed(&mut hasher), "{key:?}");
    }
    let hash = hasher.finish();
    let cached = SHARED_GPU_OBJECTS.with_borrow_mut(|objects| {
        if objects.as_ref().is_none_or(|(owner, _)| owner != device) {
            *objects = Some((device.clone(), SharedGpuObjects::default()));
        }
        objects.as_mut().and_then(|(_, shared)| pick(shared).get(&hash).cloned())
    });
    if let Some(object) = cached {
        return object;
    }
    // Created outside the borrow: creating an object may build another.
    let object = create();
    SHARED_GPU_OBJECTS.with_borrow_mut(|objects| {
        if let Some((_, shared)) = objects.as_mut() {
            pick(shared).insert(hash, object.clone());
        }
    });
    object
}

pub(crate) fn shared_shader_module(
    device: &wgpu::Device,
    mut descriptor: wgpu::ShaderModuleDescriptor<'_>,
) -> wgpu::ShaderModule {
    // On OpenGL naga writes an invariant position that a fragment stage reads
    // as `invariant gl_FragCoord;`, which older drivers (AMD's legacy one)
    // refuse to compile. `@invariant` is there for Metal's fast math only.
    if let wgpu::ShaderSource::Wgsl(source) = &descriptor.source {
        if source.contains("@invariant") && device.adapter_info().backend == wgpu::Backend::Gl {
            descriptor.source = wgpu::ShaderSource::Wgsl(source.replace("@invariant ", "").into());
        }
    }
    let key = match &descriptor.source {
        wgpu::ShaderSource::Wgsl(source) => (descriptor.label, source.clone()),
        _ => return device.create_shader_module(descriptor),
    };
    with_shared_gpu_objects(device, &key, |shared| &mut shared.shaders, || {
        device.create_shader_module(descriptor)
    })
}

pub(crate) fn shared_bind_group_layout(
    device: &wgpu::Device,
    descriptor: &wgpu::BindGroupLayoutDescriptor<'_>,
) -> wgpu::BindGroupLayout {
    with_shared_gpu_objects(device, descriptor, |shared| &mut shared.bind_group_layouts, || {
        device.create_bind_group_layout(descriptor)
    })
}

pub(crate) fn shared_pipeline_layout(
    device: &wgpu::Device,
    descriptor: &wgpu::PipelineLayoutDescriptor<'_>,
) -> wgpu::PipelineLayout {
    with_shared_gpu_objects(device, descriptor, |shared| &mut shared.pipeline_layouts, || {
        device.create_pipeline_layout(descriptor)
    })
}

pub(crate) fn shared_render_pipeline(
    device: &wgpu::Device,
    descriptor: &wgpu::RenderPipelineDescriptor<'_>,
) -> wgpu::RenderPipeline {
    with_shared_gpu_objects(device, descriptor, |shared| &mut shared.render_pipelines, || {
        device.create_render_pipeline(descriptor)
    })
}
