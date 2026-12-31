// GPU rendering primitives, shader::Program / shader::Primitive impls,
// and entity render-style helpers for the Scene.

mod plan_motion;
mod view_part;
pub use view_part::{PlottedView, ViewPart};

mod prepare;
mod draw;
mod signature;
mod placement;
mod environment;
mod gpu_report;
mod display_style;
mod object_style;
mod glyphs;
mod view_build;
mod face3d;
mod outlines;
mod arena_base;
#[cfg(test)]
use prepare::lod_step;
use signature::*;
pub(in crate::scene) use placement::*;
use gpu_report::*;
#[cfg(all(test, feature = "performance-audit"))]
pub use gpu_report::performance_audit_report_gpu_live;
pub use object_style::*;
pub(in crate::scene) use face3d::*;
use outlines::*;
pub(in crate::scene) use arena_base::*;

use super::overlay_window::{OverlayIndex, OverlayWindow};
use crate::catalog::plot_style::PlotStyleTableExt as _;
use document::types::{Color as AcadColor, LineWeight};
use document::{Document, EntityType, Handle};
use glam::Mat4;
use iced::mouse;
use iced::widget::shader::{self, Viewport};
use iced::{Rectangle, Size};

use std::sync::Arc;

use crate::scene::WireSet;
use crate::scene::convert::tess_util;
use crate::scene::model::visual_style_model::{resolve_visual_style_handle, MeshVisualStyle};
use crate::scene::pipeline::viewcube::{hover_id, VIEWCUBE_PX};
use crate::scene::pipeline::text_set::TextSet;
use crate::scene::pipeline::MultiPipeline;
use crate::scene::{
    vp_effective_scale, Camera, HatchModel, ImageModel, MeshList, NavPerfSample, Scene,
    SceneLight, Uniforms, ViewportInstance, WireModel,
};
pub use crate::display::linetype_style::{
    layer_linetype_name_for_viewport, linetype_name_for_common_viewport, resolve_pattern,
    viewport_override, viewport_override_for_layer,
};

/// Floor for the display plot style caches. Each entry is a styled copy of a
/// whole wire set, so the cap follows what one frame draws: a floor of 24 kept
/// a copy per layout visited until memory ran out (#3260).
const DISPLAY_STYLE_CACHE_LIMIT: usize = 4;
const MM_TO_PX: f32 = 96.0 / 25.4;

// ── Camera hover state (shader::Program::State) ───────────────────────────

#[derive(Clone, Default)]
pub struct CameraState {
    pub hover_region: Option<usize>,
}

#[derive(Clone, Copy)]
struct ViewportLightingSettings {
    force_default: bool,
    default_type: i16,
    ambient: [f32; 3],
    sun_handle: Handle,
}

#[derive(Clone)]
struct ViewportDisplaySettings {
    visual_style: Option<MeshVisualStyle>,
    brightness: f32,
    contrast: f32,
    background: ViewportBackgroundSettings,
}

#[derive(Clone, Default, Debug)]
pub struct CachedDocumentRenderEnvironment {
    pub fog: Option<([f32; 4], [f32; 4], [f32; 4])>,
    pub environment: Option<([f32; 4], crate::scene::model::image_model::DecodedImage)>,
    pub preset_environment:
        Option<([f32; 4], crate::scene::model::image_model::DecodedImage)>,
}

#[derive(Clone, Debug)]
struct ViewportBackgroundSettings {
    base: [f32; 4],
    colors: [[f32; 4]; 5],
    params: [f32; 4],
    image_params: [f32; 4],
    image_transform: [f32; 4],
    environment_params: [f32; 4],
    fog_color: [f32; 4],
    fog_params: [f32; 4],
    fog_distances: [f32; 4],
    image: Option<crate::scene::model::image_model::DecodedImage>,
    environment: Option<crate::scene::model::image_model::DecodedImage>,
}

impl ViewportBackgroundSettings {
    fn canvas(color: [f32; 4]) -> Self {
        Self {
            base: color,
            colors: [[0.0; 4]; 5],
            params: [0.0; 4],
            image_params: [0.0; 4],
            image_transform: [0.0, 0.0, 1.0, 1.0],
            environment_params: [0.0, 0.0, 0.25, 0.35],
            fog_color: [0.0, 0.0, 0.0, 1.0],
            fog_params: [0.0; 4],
            fog_distances: [0.0, 1.0, 0.0, 0.0],
            image: None,
            environment: None,
        }
    }
}

impl Default for ViewportDisplaySettings {
    fn default() -> Self {
        Self {
            visual_style: None,
            brightness: 0.0,
            contrast: 0.0,
            background: ViewportBackgroundSettings::canvas([0.0; 4]),
        }
    }
}

impl Default for ViewportLightingSettings {
    fn default() -> Self {
        Self {
            force_default: true,
            default_type: 1,
            ambient: [0.18; 3],
            sun_handle: Handle::NULL,
        }
    }
}

/// The light of a view that brings none of its own hangs from the viewer: where each
/// source stands (right, up and towards the eye) and its strength. Soft studio
/// light: a key and a fill not much weaker, over a raised ambient floor, so faces
/// turned away keep their colour.
pub(in crate::scene) const DEFAULT_LIGHTS: [(glam::Vec3, f32); 2] =
    [(glam::Vec3::new(0.5, 0.8, 0.6), 0.55), (glam::Vec3::new(-0.7, 0.3, 0.4), 0.4)];
pub(in crate::scene) const DEFAULT_AMBIENT: f32 = 0.3;
/// What the screen leaves of the colour of a 3D face in a shaded view, so that its edges
/// show on it (`face3d.wgsl`).
pub(in crate::scene) const FACE3D_SHADE: f32 = 0.45;

// ── GPU primitive ─────────────────────────────────────────────────────────

/// Everything needed to render one viewport: its geometry, camera, render
/// mode, and the screen rectangle it occupies. The unified renderer carries
/// a `Vec<ViewportData>` (one per tiled / floating viewport); each gets its
/// own inner `Pipeline` instance drawn into its own rectangle.
/// [`ViewportData::arena_base`].
#[derive(Clone, Debug)]
pub struct ArenaBase {
    pub(in crate::scene) wires: std::sync::Weak<Vec<WireModel>>,
    /// Keeps `wires` alive until the view is prepared.
    pub(in crate::scene) _wires_copy: Option<Arc<Vec<WireModel>>>,
    pub(in crate::scene) content_id: u64,
    pub(in crate::scene) patch: Option<(u64, Arc<crate::scene::WireGpuPatch>)>,
    pub(in crate::scene) overlay: Arc<Vec<WireModel>>,
    pub(in crate::scene) overlay_id: u64,
    /// Content before the upload window was applied. Only successive
    /// windows of the same view content can reuse block buffers.
    window_source: Option<u64>,
    motion_preview: Option<plan_motion::Plan>,
    // Allow the same active camera to draw its next gesture without
    // uploading the same lines again. Inactive views release the buffers.
    keep_motion: Option<u64>,
    /// Current view, even when the padded upload window is reused.
    draw_window: Option<OverlayWindow>,
    /// The parts of `overlay` other views may draw alike, uploaded once for
    /// all of them; the wires after the last part are this view's own.
    pub(in crate::scene) overlay_parts: Arc<Vec<OverlayPart>>,
    /// The overlay's glyphs; `ViewportData::text_verts` then holds the
    /// base's, shared by every view of it.
    pub(in crate::scene) overlay_text: Arc<TextSet>,
    /// A viewport freezing layers: the base objects it hides (its overlay
    /// draws the references it shows filtered), with their signature. Its
    /// block, circle and ellipse uploads are then its own.
    pub(in crate::scene) hidden: Option<Arc<rustc_hash::FxHashSet<document::Handle>>>,
    pub(in crate::scene) hidden_sig: u64,
}

/// The content id a viewport's wire arena holds: the shared base's when it
/// draws one.
fn arena_content_of(vp: &ViewportData) -> u64 {
    vp.arena_base.as_ref().map_or(vp.wire_content_id, |base| base.content_id)
}

/// The slot of an earlier viewport of the frame that owns an arena of
/// `content`, among `earlier` (content, slot) pairs: the first that holds
/// it, not merely the first that shows it. A viewport that kept its frame
/// does not draw and still holds the arena of the content it drew last.
/// Asking only the first viewport showing the content then found no owner,
/// and each later viewport built a copy of its own.
fn earlier_arena_owner(
    earlier: impl Iterator<Item = (u64, usize)>,
    content: u64,
    owns: impl Fn(usize) -> bool,
) -> Option<usize> {
    earlier
        .filter(|&(shown, _)| shown == content)
        .map(|(_, slot)| slot)
        .find(|&slot| owns(slot))
}

#[derive(Clone, Debug)]
pub struct ViewportData {
    /// Stable identity of the source viewport (its entity handle / tile index /
    /// sheet role). The renderer addresses pipeline slots by list index but
    /// drops off-canvas viewports, so this lets the slot detect when it has been
    /// reused by a different viewport and reset its (index-addressed) caches.
    pub(in crate::scene) instance_id: u64,
    /// Limit a quick return to one Model tile or one layout viewport.
    model_tile: bool,
    content_viewport: bool,
    active: bool,
    /// A Model visibility change may leave whole regular wire buffers intact.
    reuse_visibility_buffers: bool,
    /// Weak resident source. Scene owns the strong Arc; retaining another one
    /// in the previous shader Primitive prevented the next UI event from
    /// splicing a changed entity in place and forced a full rebuild.
    pub(in crate::scene) wires: std::sync::Weak<Vec<WireModel>>,
    /// Keeps `wires` alive when they are a copy made for display (the set
    /// without its 3D faces, recoloured by a plot style, the sheet's own)
    /// and not the resident set. Only a bounded cache owns such a copy, and
    /// it can let the copy go while the frame's other viewports are built:
    /// the viewport was then left out of the frame and kept showing the
    /// image it had.
    pub(in crate::scene) _wires_copy: Option<Arc<Vec<WireModel>>>,
    /// The plain points this viewport shows, which are in no wire set.
    pub(in crate::scene) points: Arc<crate::scene::point_table::PointTable>,
    /// This content viewport's non-rectangular clip boundary (paper layouts
    /// only), as a polygon already projected into the viewport's render-target
    /// NDC. The GPU stamps it into the stencil so content is clipped to the
    /// shape. Empty for rectangular viewports, the paper sheet, and Model space.
    pub(in crate::scene) clip_boundary_ndc: Arc<Vec<[f32; 2]>>,
    /// Live command-preview / interim / grip-drag overlay wires. Kept out of
    /// the main `wires` buffer so a drag re-uploads only this small set each
    /// frame, never the resident base buffer. Drawn on top in the wire pass.
    pub(in crate::scene) preview_wires: Arc<Vec<WireModel>>,
    /// The halo wires of the preview set (`WireModel::is_halo`), drawn only
    /// into the halo mask.
    pub(in crate::scene) halo_wires: Arc<Vec<WireModel>>,
    /// Non-current scale representations of selected or hovered annotative
    /// entities. Uploaded with the xray highlight instead of the resident set.
    pub(in crate::scene) annotation_context_wires: Arc<Vec<WireModel>>,
    pub(in crate::scene) selected_annotation_context_wires: Arc<Vec<WireModel>>,
    /// One/few live hatch models for grip editing. Uploaded through a separate
    /// tiny GPU batch so the resident hatch buffer remains untouched.
    pub(in crate::scene) preview_hatches: Arc<Vec<HatchModel>>,
    /// The selected fills, drawn only into the hover / selection halo mask.
    pub(in crate::scene) selection_hatches: Arc<Vec<HatchModel>>,
    /// 3DFACE entity wires — separated so they are uploaded to the dedicated
    /// face3d pipeline (fill + batched edges) instead of N individual WireGpu.
    pub(in crate::scene) face3d_wires: Arc<Vec<WireModel>>,
    /// SDF text-quad vertices (Phase 2b). Empty unless `OCS_TEXT_SDF` is set.
    pub(in crate::scene) text_verts: Arc<TextSet>,
    /// Live grip-drag / command-preview glyph quads. Kept out of the epoch-cached
    /// `text_verts` and uploaded to a per-frame buffer, so text dragged by a grip
    /// stays visible even though it's hidden from the base text set (issue #316).
    pub(in crate::scene) preview_text_verts: Arc<Vec<crate::scene::pipeline::text_gpu::TextVertex>>,
    /// Per-entity normalized draw-order depth (handle.value() → (0,1)), used
    /// by the wire / face3d pipelines as a clip-z bias. WireModels carry no
    /// depth field (84 construction sites); the bias is looked up by handle
    /// at GPU-upload time from this map instead.
    /// See `Scene::draw_depth_generation`. Cached uploads that bake a depth are
    /// only reusable while this is unchanged.
    pub(in crate::scene) draw_depth_generation: u64,
    pub(in crate::scene) draw_depths: std::sync::Weak<crate::scene::slot_table::DrawDepthMap>,
    /// Where the meshes lie in the draw order (`Scene::solid_draw_order`).
    pub(in crate::scene) mesh_orders: Arc<crate::scene::slot_table::DrawDepthMap>,
    /// Keeps `draw_depths` alive for off-screen async captures even if the
    /// live scene mutates or closes before the worker thread prepares.
    pub(in crate::scene) _draw_depths_copy: Option<Arc<crate::scene::slot_table::DrawDepthMap>>,
    pub(in crate::scene) hatches: Arc<Vec<HatchModel>>,
    /// Wipeout fills — rendered in a separate pass AFTER wires.
    pub(in crate::scene) wipeout_hatches: Arc<Vec<HatchModel>>,
    pub(in crate::scene) images: Arc<Vec<ImageModel>>,
    /// Point cloud sprites; empty on the paper sheet and in 2D wireframe.
    pub(in crate::scene) point_clouds: Arc<crate::scene::model::point_cloud::PointCloudSet>,
    /// Point cloud lighting and density for this view: `[mode, source,
    /// drawn fraction, _, light direction x, y, z, _]`.
    pub(in crate::scene) point_cloud_light: [f32; 12],
    /// Live-section planes clipping the point clouds (`n·p + d >= 0` kept).
    pub(in crate::scene) point_cloud_clip: Vec<[f64; 4]>,
    pub(in crate::scene) meshes: Arc<MeshList>,
    pub(in crate::scene) background_image: Option<crate::scene::model::image_model::DecodedImage>,
    pub(in crate::scene) environment_image: Option<crate::scene::model::image_model::DecodedImage>,
    pub(in crate::scene) uniforms: Uniforms,
    pub(in crate::scene) live_map: Option<Arc<crate::scene::live_map::MapInView>>,
    /// World-space camera forward — the parallel view direction. DISPSILH
    /// silhouettes use this alone (not the eye position), so the outline follows
    /// the view angle and doesn't shift with pan / perspective foreshortening.
    pub(in crate::scene) view_dir: glam::Vec3,
    /// Camera rotation matrix derived from the quaternion.
    /// Used by the ViewCube pipeline — no gimbal lock.
    pub(in crate::scene) cam_rotation: Mat4,
    /// Camera-only rotation (no UCS) for the world-fixed compass cardinals, so
    /// N/E/S/W stay aligned to world even as the cube reorients with the UCS.
    pub(in crate::scene) compass_rotation: Mat4,
    pub(in crate::scene) hover_region: Option<usize>,
    pub(in crate::scene) viewcube_opacity: f32,
    pub(in crate::scene) show_viewcube: bool,
    /// Set when REDRAW/REDRAWALL requested a forced re-rasterize of this
    /// viewport this frame — bypasses the scene-render cache even if the
    /// signature is unchanged. Consumed (reset) in `prepare`.
    pub(in crate::scene) force_rasterize: bool,
    /// Draw every mesh at its full level of detail, whatever its size on
    /// the target: a plot's raster under vector edges taken from the exact
    /// geometry.
    pub(in crate::scene) full_mesh_detail: bool,
    /// Header.fill_mode (FILLMODE): when false, hatch / wipeout / face3d-fill
    /// uploads short-circuit so the renderer draws only wireframe.
    pub(in crate::scene) fill_mode: bool,
    /// Per-view "Wireframe vs Solid" toggle. When `true`, 3D face fills
    /// are dropped on the upload path so 3D faces draw as edges only.
    /// Hatch / wipeout uploads are deliberately *not* gated by this flag —
    /// the user toggle should only affect 3D solids, not 2D fills.
    pub(in crate::scene) view_wireframe: bool,
    /// Legacy planar SOLID interiors remain filled in the optimized 2-D
    /// wireframe, but become outlines in the 3-D wireframe. HATCH uses its
    /// own pipeline and is intentionally unaffected.
    pub(in crate::scene) show_2d_solid_fills: bool,
    /// How much of the entity draw order the viewport keeps: all of it, or
    /// in the 3-D wireframe only enough to settle objects in one plane
    /// ([`crate::scene::pipeline::WIREFRAME_3D_DRAW_ORDER_SHARE`]); then 1
    /// in the 2-D wireframe, where the order alone decides what is on top, 2
    /// in another style seen straight from above, 0 elsewhere (see [`crate::scene::pipeline::Pipeline::set_draw_order_share`]).
    pub(in crate::scene) draw_order_share: [f32; 2],
    /// Whether the active render mode wants 3D mesh fills uploaded. Off
    /// in `Wireframe2D` / `Wireframe3D`; on for every shaded variant. Set
    /// at the same point `view_wireframe` is computed so the two stay in
    /// lock-step for the gating logic in `prepare()`.
    pub(in crate::scene) mesh_fill: bool,
    /// Whether the active render mode wants 3D mesh / face edges
    /// rendered on top of fills. Most shaded modes turn this off; the
    /// `*WithEdges` variants and the pure wireframes leave it on.
    pub(in crate::scene) show_3d_edges: bool,
    /// Draw view-dependent silhouette outlines on curved solid faces.
    /// HiddenLine enables them as part of the visual style; wireframe modes
    /// continue to follow the document's DISPSILH setting.
    pub(in crate::scene) display_silhouette: bool,
    /// HiddenLine routes 3D fills through a depth-only prepass so edges
    /// occluded by closer geometry are culled by the LessEqual depth
    /// test on the wire passes that follow.
    pub(in crate::scene) hidden_line: bool,
    /// HiddenLine draws the edges behind faces dashed.
    pub(in crate::scene) occluded_edges: bool,
    /// Interaction LOD: when true the (per-pixel, GPU-dominating) hatch pass is
    /// skipped this frame because the view is actively being navigated. Folded
    /// into the render signature so the settle frame re-renders hatches once and
    /// the scene-render cache holds it. See [`Scene::navigating_lod`].
    pub(in crate::scene) skip_hatch: bool,
    /// The view is moving (or just stopped). A viewport whose own camera
    /// did not change then keeps its last frame, moved by whole pixels, and
    /// is drawn again at its exact sub-pixel place on the settle frame if a
    /// pan of the sheet slid it by a fraction of a pixel ([`holds_frame`]).
    pub(in crate::scene) navigating: bool,
    /// No view of the scene is moving: the levels of detail this view lacks
    /// may be built. Unlike `navigating`, true or false for a sheet as well.
    pub(in crate::scene) lod_resting: bool,
    /// True when this viewport must not paint a canvas of its own. A floating
    /// viewport on a paper layout sits ON the sheet: anything it painted first
    /// would cover the page it is supposed to be a window in.
    pub(in crate::scene) skip_background: bool,
    /// Its points alone, for a plot of the rest as lines ([`ViewPart::Points`]).
    points_alone: bool,
    pub(in crate::scene) geometry_epoch: u64,
    /// For the retained frame only. Uploads and edits use the actual geometry epoch.
    frame_epoch: u64,
    /// Camera generation captured when this Primitive was assembled. Paired
    /// with `geometry_epoch` so the per-frame scissor / LOD recompute runs.
    pub(in crate::scene) camera_generation: u64,
    /// Content id of `wires`. Stable across camera moves (the Model wire set is
    /// held static), so `prepare` skips re-uploading the world-space wire buffer
    /// when only the camera moved. Non-tile and preview/interim frames carry a
    /// fresh id each time → always re-upload.
    pub(in crate::scene) wire_content_id: u64,
    /// GPU wire-arena handoff (`OCS_WIRE_GPU_PATCH`): `(prev_gen, changed)` when
    /// this Model set reached `wire_content_id` by an incremental resident patch,
    /// so `prepare` can patch just those entities' slabs. `None` ⇒ full build.
    pub(in crate::scene) wire_patch: Option<(u64, Arc<crate::scene::WireGpuPatch>)>,
    /// The scale-free base the wire arena draws instead of `wires`, shared by
    /// the Model view and every viewport of every scale, and the few wires
    /// only this view shows (see `Scene::model_base_wires`).
    pub(in crate::scene) arena_base: Option<ArenaBase>,
    /// Selected handles only (no hover) — solid meshes tint these blue.
    pub(in crate::scene) selected_handles: Arc<rustc_hash::FxHashSet<document::Handle>>,
    /// Currently hovered selectable unit — solid meshes tint it orange.
    pub(in crate::scene) hover_handles: Arc<rustc_hash::FxHashSet<document::Handle>>,
    /// Bumped on selection / hover change. Paired with `wire_content_id` to
    /// decide when the xray overlay batch needs rebuilding.
    pub(in crate::scene) selection_generation: u64,
    /// Bumped on hover / box-preview / constraint / filter changes only. Lets
    /// the xray overlay rebuild its (small) hover half on a rollover without
    /// re-emitting the committed selection's GPU buffers.
    pub(in crate::scene) hover_generation: u64,
    separate_wire_highlights: bool,
    /// Signature of the *selected set* only (not hover). Gates the static-buffer
    /// re-upload (hatch tint, issue #71) so a hover doesn't re-upload every
    /// hatch / face3d buffer on hatch-heavy drawings.
    pub(in crate::scene) selected_sig: u64,
    /// Screen rectangle this viewport fills, **normalized** to the widget
    /// bounds (each component in 0..1). A single full-widget view is
    /// `(0, 0, 1, 1)`; tiled / floating viewports are sub-rectangles.
    /// Normalized form lets `render()` derive the physical sub-clip from
    /// the surface clip without needing the scale factor.
    pub(in crate::scene) screen_rect: Rectangle,
}

#[derive(Debug)]
pub struct Primitive {
    pub(in crate::scene) scene_owner: std::sync::Weak<()>,
    /// One entry per viewport drawn this frame (≥1).
    pub(in crate::scene) viewports: Vec<ViewportData>,
    /// Background color used to clear each viewport's MSAA buffer.
    pub(in crate::scene) bg_color: [f32; 4],
    /// Active Iced theme text colour for GPU-rendered ViewCube labels.
    pub(in crate::scene) viewcube_text_color: [f32; 4],
    /// Color used to draw the selection highlight overlay wires.
    pub(in crate::scene) selection_color: [f32; 4],
    /// Whether the selection is highlighted at all (off in exported and
    /// plotted pictures).
    pub(in crate::scene) selection_effect: bool,
    /// SELECTIONEFFECT: the highlight rings the objects with light (on) or
    /// draws them in the highlight colour (off).
    pub(in crate::scene) selection_glow: bool,
    /// Selection highlight extra width (px): widens the halo reach.
    pub(in crate::scene) selection_widen: f32,
    /// Selection halo width (px): how far the halo reaches.
    pub(in crate::scene) selection_halo: f32,
    /// One input-to-render sample, carried only when PERF tracing is enabled.
    pub(in crate::scene) nav_perf: Option<NavPerfSample>,
    // Only the live layer frame hands its pick source to the worker.
    pub(in crate::scene) layer_pick: Option<crate::scene::LayerPickDelivery>,
    /// The scene's `geometry_epoch` when the frame was built.
    pub(in crate::scene) geometry_epoch: u64,
    /// Shared display scale factor slot updated by `prepare_inner`.
    pub(in crate::scene) display_scale: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    /// Slot keys of the content viewports of the layout on screen that this
    /// frame leaves off the canvas (`viewport_data_for` drops a viewport with
    /// less than a pixel on it). Their slots keep their uploads while the
    /// device is healthy and the drawing unchanged: see
    /// `MultiPipeline::note_off_canvas`.
    pub(in crate::scene) off_canvas: Vec<u64>,
}

/// Flags the render pipeline consumes, derived from
/// [`document::entities::ViewportRenderMode`]. Each shaded variant fills
/// 3D faces and meshes; the pure wireframes drop the fill and keep only
/// edges. The optimized 2-D wireframe retains planar SOLID interiors and
/// entity draw order; the 3-D wireframe outlines them and lets true depth
/// decide, keeping draw order only between objects in one plane.
/// `*WithEdges` variants render both. HiddenLine uses a depth
/// prepass: face/mesh fills are uploaded but routed through depth-only
/// pipelines so hidden edges drop out. `FlatShaded` vs `GouraudShaded`
/// differ in shader uniform only and produce identical fill flags here.
#[derive(Clone, Copy, Debug)]
pub struct RenderModeFlags {
    pub face3d_fill: bool,
    pub mesh_fill: bool,
    pub show_3d_edges: bool,
    pub hidden_line: bool,
    pub show_2d_solid_fills: bool,
    /// `true` for FlatShaded / FlatShadedWithEdges. The mesh shader
    /// reads `Uniforms.flat_shade` and replaces the smooth per-vertex
    /// normal with a per-triangle face normal so each triangle reads
    /// as a single tone.
    pub flat_shade: bool,
}

pub fn render_mode_flags(mode: document::entities::ViewportRenderMode) -> RenderModeFlags {
    use document::entities::ViewportRenderMode as M;
    match mode {
        M::Wireframe2D => RenderModeFlags {
            face3d_fill: false,
            mesh_fill: false,
            show_3d_edges: true,
            hidden_line: false,
            show_2d_solid_fills: true,
            flat_shade: false,
        },
        M::Wireframe3D => RenderModeFlags {
            face3d_fill: false,
            mesh_fill: false,
            show_3d_edges: true,
            hidden_line: false,
            show_2d_solid_fills: false,
            flat_shade: false,
        },
        M::HiddenLine => RenderModeFlags {
            face3d_fill: true,
            mesh_fill: true,
            show_3d_edges: true,
            hidden_line: true,
            show_2d_solid_fills: true,
            flat_shade: false,
        },
        M::FlatShaded => RenderModeFlags {
            face3d_fill: true,
            mesh_fill: true,
            show_3d_edges: false,
            hidden_line: false,
            show_2d_solid_fills: true,
            flat_shade: true,
        },
        M::GouraudShaded => RenderModeFlags {
            face3d_fill: true,
            mesh_fill: true,
            show_3d_edges: false,
            hidden_line: false,
            show_2d_solid_fills: true,
            flat_shade: false,
        },
        M::FlatShadedWithEdges => RenderModeFlags {
            face3d_fill: true,
            mesh_fill: true,
            show_3d_edges: true,
            hidden_line: false,
            show_2d_solid_fills: true,
            flat_shade: true,
        },
        M::GouraudShadedWithEdges => RenderModeFlags {
            face3d_fill: true,
            mesh_fill: true,
            show_3d_edges: true,
            hidden_line: false,
            show_2d_solid_fills: true,
            flat_shade: false,
        },
    }
}

// ── shader::Primitive impl ────────────────────────────────────────────────

impl shader::Primitive for Primitive {
    type Pipeline = MultiPipeline;

    fn prepare(
        &self,
        pipeline: &mut MultiPipeline,
        device: &iced::wgpu::Device,
        queue: &iced::wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let key = self.content_key();
        if pipeline.draw_faults.has(key) {
            return;
        }
        let panicked = super::draw_guard::panicked(|| {
            self.prepare_inner(
                pipeline,
                device,
                queue,
                bounds,
                viewport.physical_size(),
                viewport.scale_factor(),
                false,
            );
        });
        if panicked {
            pipeline.draw_faults.add(key);
            pipeline.forget_after_draw_panic();
        }
    }

    fn render(
        &self,
        pipeline: &MultiPipeline,
        encoder: &mut iced::wgpu::CommandEncoder,
        target: &iced::wgpu::TextureView,
        clip: &Rectangle<u32>,
    ) {
        let key = self.content_key();
        if pipeline.draw_faults.has(key) {
            return;
        }
        if super::draw_guard::panicked(|| self.render_inner(pipeline, encoder, target, clip, false))
        {
            pipeline.draw_faults.add(key);
        }
    }
}

impl Primitive {
    /// A key that changes when the scene's geometry or the set of viewports
    /// changes, and not for a camera move or a preview. The draw guard does
    /// not draw again the data of a frame whose draw panicked.
    pub(in crate::scene) fn content_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = rustc_hash::FxHasher::default();
        self.scene_owner.as_ptr().hash(&mut h);
        self.geometry_epoch.hash(&mut h);
        for vp in &self.viewports {
            vp.instance_id.hash(&mut h);
            vp.draw_depth_generation.hash(&mut h);
        }
        h.finish().max(1)
    }

    /// Prepare the viewport drawn as render instance `instance_id` for a
    /// plot that draws its solids' edges as vectors over its raster: every
    /// mesh at full detail, so faces and edges meet, and without the edges
    /// and silhouettes the visual style would rasterize under the vectors.
    /// False when the frame has no such viewport.
    pub fn plot_with_vector_edges(&mut self, instance_id: u64) -> bool {
        let Some(vp) = self.viewports.iter_mut().find(|vp| vp.instance_id == instance_id) else {
            return false;
        };
        vp.full_mesh_detail = true;
        vp.show_3d_edges = false;
        vp.display_silhouette = false;
        true
    }

    /// Headless off-screen equivalent of [`shader::Primitive::prepare`] that
    /// leaves global GUI HiDPI scale and GPU status counters untouched.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare_offscreen(
        &self,
        pipeline: &mut MultiPipeline,
        device: &iced::wgpu::Device,
        queue: &iced::wgpu::Queue,
        bounds: &Rectangle,
    ) {
        let physical_size = iced::Size::new(
            bounds.width.round().max(1.0) as u32,
            bounds.height.round().max(1.0) as u32,
        );
        self.prepare_inner(pipeline, device, queue, bounds, physical_size, 1.0, true);
    }

    /// Headless off-screen equivalent of [`shader::Primitive::render`] that
    /// skips GUI frame telemetry.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_offscreen(
        &self,
        pipeline: &MultiPipeline,
        encoder: &mut iced::wgpu::CommandEncoder,
        target: &iced::wgpu::TextureView,
        clip: &Rectangle<u32>,
    ) {
        self.render_inner(pipeline, encoder, target, clip, true);
    }

}

/// The multiplier model-space linetypes take from the annotation scale, or
/// `None` when they keep their drawing-unit lengths (MSLTSCALE off, or no usable
/// CANNOSCALEVALUE).
pub(in crate::scene) fn model_linetype_ratio(document: &Document) -> Option<f32> {
    if !crate::scene::annotative::model_linetypes_follow_annotation(document) {
        return None;
    }
    let ratio = 1.0 / document.header.annotation_scale_value;
    (ratio.is_finite() && ratio > 1e-9).then_some(ratio as f32)
}

/// FROM uses the overlay tracking cadence in pixels, independent of zoom and
/// annotation / paper-space linetype scaling. GPU wire patterns are world units.
pub fn scale_from_guide_dashes(wires: &mut [WireModel], world_per_pixel: f32, linetype_scale: f32) {
    let raw_scale = world_per_pixel / linetype_scale;
    let scale = raw_scale.max(1e-6);
    for wire in wires.iter_mut().filter(|wire| wire.name == "from_guide") {
        if scale > raw_scale {
            // Keep GPU dash activation above its epsilon, with equivalent stations.
            let length = wire.point_world(0, 1.0).distance(wire.point_world(1, 1.0));
            let station = (length * (scale / raw_scale) as f64) as f32;
            wire.pattern_stations = vec![0.0, station, station];
        }
        wire.scale_dash_pattern(scale);
    }
}

/// The display's device pixels per logical pixel, as the viewport last drew.
static DEVICE_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

/// Device pixels per logical pixel of the drawing viewport.
pub fn device_scale() -> f32 {
    f32::from_bits(DEVICE_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

static CANVAS_ORIGIN: [std::sync::atomic::AtomicU32; 2] = [std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicU32::new(0)];

/// Where the drawing canvas last drawn starts in its window, in device
/// pixels (the program's own bounds start at its corner).
pub fn canvas_origin_px() -> (f32, f32) {
    let load = |i: usize| f32::from_bits(CANVAS_ORIGIN[i].load(std::sync::atomic::Ordering::Relaxed));
    (load(0), load(1))
}

#[cfg(test)]
#[path = "off_canvas_slot_tests.rs"]
mod off_canvas_slot_tests;

#[cfg(test)]
#[path = "settle_frame_tests.rs"]
mod settle_frame_tests;

#[cfg(test)]
#[path = "faces_detail_tests.rs"]
mod faces_detail_tests;

#[cfg(test)]
mod arena_owner_tests;
#[cfg(test)]
mod preview_signature_tests;
#[cfg(test)]
mod pixel_placement_tests;
#[cfg(test)]
mod cold_upload_split_tests;
#[cfg(test)]
mod layer0_inherit_tests;
#[cfg(test)]
mod plan_view_tests;
