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

mod analytic_copy;
mod blit_pipelines;
mod fill_pipelines;
mod line_pipelines;
mod mesh_pipelines;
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
mod cull;
#[cfg(test)]
mod depth_tests;
pub mod device_capabilities;
mod draw;
pub mod ellipse_gpu;
pub mod face3d_gpu;
pub mod gpu_budget;
mod gpu_live;
mod gpu_status;
mod gpu_threads;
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
mod highlights;
pub mod image_gpu;
pub mod live_map_gpu;
mod mesh_batches;
pub mod mesh_gpu;
#[cfg(test)]
mod paper_lineweight_tests;
#[cfg(test)]
mod see_through_tests;
#[cfg(test)]
mod selection_halo_tests;
#[cfg(test)]
mod text_highlight_depth_tests;
mod shared_objects;
mod silhouettes;
mod slots;
mod targets;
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

pub use analytic_copy::*;
pub use circle_gpu::{CircleGpu, CircleInstance};
pub(crate) use cull::*;
use draw::*;
pub use draw::{RenderPlace, SolidStyle};
pub use ellipse_gpu::{EllipseGpu, EllipseInstance};
pub use face3d_gpu::{Face3DGpu, FaceSource};
pub use gpu_live::GpuLiveBytes;
pub use gpu_status::*;
pub use highlights::HighlightSource;
pub use image_gpu::ImageGpu;
pub(crate) use shared_objects::*;
pub use silhouettes::*;
use slots::*;
pub(in crate::scene) use targets::*;
pub use uniforms::Uniforms;
pub use viewcube::ViewCubePipeline;
pub use wipeout_gpu::WipeoutGpu;
pub use wire_arena::ArenaPatch;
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
    /// The drawing's plain points: the layout of their glyph, the pipelines
    /// that match the wires' three, and what this slot draws of them.
    pub(in crate::scene) point_glyph_bgl: wgpu::BindGroupLayout,
    pub(in crate::scene) points: point_gpu::PointPass,
    /// Stamps clip-boundary polygons into the stencil buffer (viewports + XCLIP).
    clip_mask_pipeline: wgpu::RenderPipeline,
    circle_preview_overlay_pipeline: wgpu::RenderPipeline,
    ellipse_preview_overlay_pipeline: wgpu::RenderPipeline,
    text_preview_overlay_pipeline: wgpu::RenderPipeline,
    pub(in crate::scene) preview_overlay_direct: bool,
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
    /// SDF text-quad pipelines (Phase 2b): draw per-glyph quads sampling the
    /// shared glyph atlas. Fed only when `OCS_TEXT_SDF` is set (else no verts).
    text_pipelines: text_gpu::TextPipelines,
    circle_pipelines: circle_gpu::CirclePipelines,
    ellipse_pipelines: ellipse_gpu::EllipsePipelines,
    wire_pipelines: line_pipelines::WirePipelines,
    point_pipelines: line_pipelines::PointPipelines,
    block_wire_pipelines: line_pipelines::BlockWirePipelines,
    shadow_pipelines: mesh_pipelines::ShadowPipelines,
    mesh_pipelines: mesh_pipelines::MeshPipelines,
    face_pipelines: mesh_pipelines::Face3DPipelines,
    blit_pipelines: blit_pipelines::BlitPipelines,
    mesh_material_bgl: wgpu::BindGroupLayout,
    mesh_default_material_bind_group: wgpu::BindGroup,
    mesh_default_material_memory: mesh_gpu::MaterialMemory,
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
    /// Threads whose outlines are not wanted any more.
    silhouettes_left: gpu_threads::GpuThreads<silhouettes::FoundSilhouettes>,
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
    /// The highlight is a halo (SELECTIONEFFECT 1), not the objects drawn
    /// in its colour; set by `upload_halo`.
    halo_glow: std::sync::atomic::AtomicBool,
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
    cached_image_source: Option<UploadedImages>,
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

/// The batches of a wire list, its index of wires by handle, and its circles
/// and ellipses.
pub type WireBuffers = (
    std::sync::Arc<Vec<WireGpu>>,
    std::sync::Arc<Vec<BlockWireGpu>>,
    std::sync::Arc<rustc_hash::FxHashMap<u64, Vec<u32>>>,
    std::sync::Arc<Vec<CircleGpu>>,
    std::sync::Arc<Vec<EllipseGpu>>,
);

/// Images as last uploaded, with the raster level shown of each.
type UploadedImages = (std::sync::Arc<Vec<ImageModel>>, Vec<Option<u32>>);

/// Whether a selected or hovered wire is drawn highlighted. An unseen pick hull
/// (a point cloud's extents box) or a hidden frame (IMAGEFRAME 0 and its kin)
/// shows then, as it already does inside a block; hidden snap geometry never.
fn shows_highlighted(wire: &WireModel) -> bool {
    wire.display_visible || !wire.snap_only
}

impl Pipeline {

    /// Build resident batches and a handle index shared across viewport slots.
    pub fn build_wire_buffers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        block_geometry: &mut wire_gpu::BlockGeometryCache,
    ) -> WireBuffers {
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

    /// Upload the live overlay (command preview / interim / grip-drag) wires.
    /// Small and refreshed each frame they're present; kept separate from the
    /// base wire buffer so a drag never re-uploads the resident base set.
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
                wire_gpu::BlockWireSource {
                    wires: &partitioned.instanced,
                    depth_map,
                    color_override: None,
                },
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
        source: FaceSource<'_>,
        wireframe_only: bool,
    ) {
        let FaceSource { face3d_wires, all_wires, show_2d_solid_fills, depth_map, .. } = source;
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
                source,
                keep_3d_mesh_fills,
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
        self.leave_silhouette_job();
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
    pub wire_buffer_cache: rustc_hash::FxHashMap<u64, WireBuffers>,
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
    #[cfg(not(target_arch = "wasm32"))]
    threads: gpu_threads::GpuThreads<()>,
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
            match spawned {
                Ok(thread) => self.threads.push(thread),
                Err(_) => {
                    self.pending.remove(&key);
                }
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

/// Another slot's wire arena, drawn by a slot that shows the same content
/// (see `slot_and_owner` in the view's prepare).
#[derive(Clone, Copy)]
pub struct LentArena<'a> {
    pub arena: &'a wire_arena::PersistentWireArena,
    pub content_id: u64,
    pub depth_generation: u64,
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

