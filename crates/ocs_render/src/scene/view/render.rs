// GPU rendering primitives, shader::Program / shader::Primitive impls,
// and entity render-style helpers for the Scene.

mod plan_motion;
mod view_part;
pub use view_part::{PlottedView, ViewPart};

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

#[cfg(test)]
mod arena_owner_tests {
    use super::{earlier_arena_owner, physical_viewport, render_signature};
    use iced::{Rectangle, Size};

    /// A view over the shared base draws again when the base or its overlay
    /// changes, even if its own set (left unstyled under a plot style) does
    /// not: another plot style recolours only the base and the overlay.
    #[test]
    fn a_view_over_a_new_base_or_overlay_draws_again() {
        let (scene, _, _) = crate::scene::plot_style_base_tests::sheet(true);
        let primitive = crate::scene::base_walk_tests::frame(&scene);
        let view = primitive
            .viewports
            .iter()
            .find(|view| view.arena_base.is_some())
            .expect("a viewport over the base")
            .clone();
        let placement = physical_viewport(
            Rectangle { x: 0.0, y: 0.0, width: 100.0, height: 100.0 },
            Size::new(100, 100),
        );
        let signature = |view: &super::ViewportData| render_signature(view, &placement, false, false);
        let before = signature(&view);
        let mut new_base = view.clone();
        new_base.arena_base.as_mut().unwrap().content_id ^= 1;
        assert_ne!(signature(&new_base), before, "a new base draws the view again");
        let mut new_overlay = view.clone();
        new_overlay.arena_base.as_mut().unwrap().overlay_id ^= 2;
        assert_ne!(signature(&new_overlay), before, "a new overlay draws the view again");
        assert_eq!(signature(&view.clone()), before, "the same view keeps its frame");
    }

    #[test]
    fn moving_one_view_keeps_the_other_model_frames_until_a_real_edit() {
        let (mut scene, _, views) = crate::scene::plot_style_base_tests::sheet(false);
        scene.session.active_viewport = Some(views[0]);
        let bounds = Rectangle::with_size(Size::new(1000.0, 400.0));
        let signatures = |scene: &crate::scene::Scene| {
            let frame = crate::scene::base_walk_tests::frame(scene);
            frame.frame_signatures(bounds)
                .into_iter()
                .zip(&frame.viewports)
                .filter_map(|(sig, view)| view.content_viewport.then_some(sig))
                .collect::<Vec<_>>()
        };
        let before = signatures(&scene);
        assert_eq!(before.len(), views.len());
        scene.pan_active_viewport(10.0, 2.0, bounds);
        scene.zoom_active_viewport(1.0, None);
        let after = signatures(&scene);
        assert_eq!(before.iter().zip(&after).filter(|(a, b)| a != b).count(), 1);
        scene.bump_geometry();
        let edited = signatures(&scene);
        assert!(after.iter().zip(edited).all(|(a, b)| *a != b));
    }

    #[test]
    fn a_viewport_borrows_from_the_first_that_holds_the_arena() {
        // Slot 1 shows content 28 but kept its frame, holding the arena of 20;
        // slot 4 built 28.
        let earlier = [(28, 1), (28, 4)];
        let owns = |slot: usize| slot == 4;
        assert_eq!(earlier_arena_owner(earlier.into_iter(), 28, owns), Some(4));
    }

    #[test]
    fn no_viewport_holding_the_arena_leaves_none_to_borrow_from() {
        let earlier = [(28, 1), (20, 2)];
        assert_eq!(earlier_arena_owner(earlier.into_iter(), 28, |slot| slot == 2), None);
    }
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

    #[allow(clippy::too_many_arguments)]
    fn prepare_inner(
        &self,
        pipeline: &mut MultiPipeline,
        device: &iced::wgpu::Device,
        queue: &iced::wgpu::Queue,
        bounds: &Rectangle,
        physical_size: iced::Size<u32>,
        scale: f32,
        headless: bool,
    ) {
        if !headless && scale.is_finite() && scale >= 1.0 {
            DEVICE_SCALE.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
            CANVAS_ORIGIN[0].store((bounds.x * scale).to_bits(), std::sync::atomic::Ordering::Relaxed);
            CANVAS_ORIGIN[1].store((bounds.y * scale).to_bits(), std::sync::atomic::Ordering::Relaxed);
            if let Some(ds) = &self.display_scale {
                ds.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
            }
        }
        let closed = pipeline.release_closed_slots(device);
        if self.viewports.is_empty() {
            if !headless && closed > 0 {
                report_gpu_live(pipeline);
            }
            return;
        }
        let nav_prepare_started = iced::time::Instant::now();
        if !headless {
            if let Some((gap_ms, parts)) = crate::perf::take_view_to_prepare() {
                if gap_ms >= 1.0 && crate::perf::has_pending_pointer_moves() {
                    crate::perf_record!("[perf] view-to-prepare {gap_ms:>7.1}ms {parts}");
                }
            }
        }
        let errors_at_entry = if headless {
            0
        } else {
            crate::scene::pipeline::gpu_errors_seen()
        };
        let mut recovering = !headless && pipeline.gpu_error_epoch != errors_at_entry;
        if !headless {
            if recovering {
                pipeline.gpu_error_streak = pipeline.gpu_error_streak.saturating_add(1);
                pipeline.gpu_clean_frames = 0;
            } else {
                // Not every prepare is followed by a draw that can fail, so one
                // clean prepare does not end a run of failing frames.
                pipeline.gpu_clean_frames = pipeline.gpu_clean_frames.saturating_add(1);
                if pipeline.gpu_clean_frames >= 8 {
                    pipeline.gpu_error_streak = 0;
                }
            }
        }
        // Rebuilding the caches answers a rejected allocation. When the
        // frame keeps failing after that, the fault is in the draw itself:
        // rebuilding again only re-uploads the whole scene every frame, and
        // that memory piles up until the system runs out (#3189). Keep the
        // caches then, and retry the rebuild only now and then.
        const REBUILD_TRIES: u32 = 4;
        const RETRY_EVERY: u32 = 256;
        let streak = pipeline.gpu_error_streak;
        if !headless && streak > REBUILD_TRIES && streak % RETRY_EVERY != 0 {
            static REPORTED: std::sync::Once = std::sync::Once::new();
            REPORTED.call_once(|| {
                eprintln!(
                    "[gpu] every frame fails the same way; keeping GPU caches instead of rebuilding them each frame"
                );
            });
            pipeline.gpu_error_epoch = errors_at_entry;
            for inner in &mut pipeline.inners {
                inner.absorb_gpu_errors(errors_at_entry);
            }
            recovering = false;
        }
        if recovering {
            pipeline.wire_buffer_cache.clear();
            pipeline.shared_overlays.clear();
            pipeline.text_atlas = None;
            pipeline.analytic_base = None;
            pipeline.analytic_base_unshared = None;
            pipeline.mesh_batch_cache.clear();
            pipeline.block_geometry.clear();
            pipeline.previous_overlay = Default::default();
            pipeline.wire_lod.clear();
            pipeline.gpu_error_epoch = errors_at_entry;
        }
        if !headless {
            DEVICE_SCALE.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !headless {
            let const_bgl = pipeline.inners.first().and_then(|inner| inner.wire_const_bgl.clone());
            pipeline.arena_pool.start(device, queue, const_bgl.as_ref());
        }
        let instance_ids: Vec<u64> = self.viewports.iter().map(|vp| vp.instance_id).collect();
        let slots_started = crate::perf::enabled().then(iced::time::Instant::now);
        let slots = pipeline.resolve_slots(device, queue, &instance_ids);
        // The frame levels of detail are drawn and judged at.
        let lod_now = pipeline.lod_now();
        #[cfg(not(target_arch = "wasm32"))]
        if !headless {
            // Base arena levels built since, before the views draw: each
            // goes to the arena it was built for, wherever that is now; the
            // rest are let go.
            let mut no_room = Vec::new();
            for (arena, level) in pipeline.wire_lod.take_built() {
                let step = level.step;
                let mut level = Some(level);
                for inner in &mut pipeline.inners {
                    let Some(owned) = inner.wire_arena.as_mut() else {
                        continue;
                    };
                    let Some(built) = level.take() else {
                        break;
                    };
                    match owned.install_level(arena, built, queue, lod_now) {
                        crate::scene::pipeline::wire_arena::Installed::Done => break,
                        crate::scene::pipeline::wire_arena::Installed::NoRoom => {
                            no_room.push((arena, step));
                            break;
                        }
                        crate::scene::pipeline::wire_arena::Installed::NotHere(back) => {
                            level = Some(back);
                        }
                    }
                }
            }
            for (arena, step) in no_room {
                pipeline.wire_lod.base_no_room(arena, step);
            }
        }
        // The views at rest that ask for levels of detail, once every view of
        // the frame has drawn: (slot, owner slot, arena content, wires, step).
        let mut lod_requests: Vec<(usize, Option<usize>, u64, Option<Arc<Vec<WireModel>>>, i32)> =
            Vec::new();
        if !headless {
            pipeline.note_off_canvas(&slots, &self.off_canvas, self.geometry_epoch);
        }
        if let Some(started) = slots_started.filter(|started| started.elapsed().as_secs_f64() > 0.005) {
            crate::perf_record!("[perf] prepare-slots {:.1}ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        // Each viewport's share of the frame, said when it is noticeable.
        struct ViewportTimer(Option<iced::time::Instant>, usize);
        impl Drop for ViewportTimer {
            fn drop(&mut self) {
                if let Some(started) = self.0 {
                    let ms = started.elapsed().as_secs_f64() * 1000.0;
                    if ms >= 5.0 {
                        crate::perf_record!("[perf] prepare-viewport index={} {ms:.1}ms", self.1);
                    }
                }
            }
        }
        let profile_memory = !headless && frame_memory_enabled();
        let mut built_any = false;
        for (i, vp) in self.viewports.iter().enumerate() {
            let wire_before = pipeline.inners[slots[i]].cached_wire_id;
            let frame_memory = (profile_memory
                && pipeline.inners[slots[i]].cached_wire_id == u64::MAX
                && vp.wire_content_id != 0)
                .then(|| self.content_key());
            let memory_stage = |stage| {
                if let Some(frame) = frame_memory {
                    report_frame_memory(frame, Some(i), stage, Some(device));
                }
            };
            memory_stage("before-viewport");
            pipeline.share_text_atlas(device, queue, slots[i]);
            let _viewport_timer = ViewportTimer(crate::perf::enabled().then(iced::time::Instant::now), i);
            // Round texture coverage, retaining fractional raster placement.
            let placement = physical_viewport(
                Rectangle {
                    x: (bounds.x + vp.screen_rect.x * bounds.width) * scale,
                    y: (bounds.y + vp.screen_rect.y * bounds.height) * scale,
                    width: vp.screen_rect.width * bounds.width * scale,
                    height: vp.screen_rect.height * bounds.height * scale,
                },
                physical_size,
            );
            if !headless {
                pipeline.adopt_idle_targets(device, slots[i], placement.size, &self.scene_owner);
            }
            // What the wire arena draws: the shared scale-free base when the
            // view has one (and the slot holds storage arenas), else the
            // view's own set. Text, fills and highlights keep the view's.
            let base_wires = vp
                .arena_base
                .as_ref()
                .filter(|_| pipeline.inners[slots[i]].wire_const_bgl.is_some())
                .and_then(|base| Some((base, base.wires.upgrade()?)));
            let arena_content = base_wires.as_ref().map_or(vp.wire_content_id, |(base, _)| base.content_id);
            let arena_patch: Option<&(u64, Arc<crate::scene::WireGpuPatch>)> = match &base_wires {
                Some((base, _)) => base.patch.as_ref(),
                None => vp.wire_patch.as_ref(),
            };
            // A storage slot showing content an earlier viewport of this frame
            // already holds an arena for draws that arena, culled for its own
            // camera: twelve viewports of one model used to upload twelve full
            // copies of it (1.4 GB) and build each on the first frame.
            let owner_slot = if crate::scene::wire_gpu_patch_enabled()
                && pipeline.inners[slots[i]].wire_const_bgl.is_some()
            {
                earlier_arena_owner(
                    self.viewports[..i]
                        .iter()
                        .zip(&slots[..i])
                        .map(|(other, &slot)| (arena_content_of(other), slot)),
                    arena_content,
                    |slot| {
                        let owner = &pipeline.inners[slot];
                        !owner.wire_borrowed
                            && owner.wire_arena_id == arena_content
                            && owner.wire_const_bgl.is_some()
                    },
                )
                    // Or a slot no viewport draws this frame that still holds
                    // it: the Model view's while a sheet is shown, now that
                    // both draw one set. Building a second copy cost ~100 ms
                    // and its memory on the first switch.
                    .or_else(|| {
                        let slot = slots[i];
                        (pipeline.inners[slot].wire_arena_id != arena_content)
                            .then(|| {
                                (0..pipeline.inners.len()).find(|&other| {
                                    let owner = &pipeline.inners[other];
                                    other != slot
                                        && !slots[..i].contains(&other)
                                        && !owner.wire_borrowed
                                        && owner.wire_arena_id == arena_content
                                        && owner.wire_arena_depth_generation == vp.draw_depth_generation
                                        && owner.wire_arena.is_some()
                                        && owner.wire_const_bgl.is_some()
                                })
                            })
                            .flatten()
                    })
            } else {
                None
            };
            // Content patched from a base another slot holds (the model at
            // another viewport scale): copy that arena on the GPU and let the
            // patch bring it forward, instead of packing and uploading every
            // wire again (~220 ms for a large model).
            if owner_slot.is_none() && crate::scene::wire_gpu_patch_enabled() {
                if let Some((base, _)) = arena_patch {
                    let slot = slots[i];
                    let target = &pipeline.inners[slot];
                    let bgl = target.wire_const_bgl.clone().filter(|_| {
                        target.wire_arena_id != *base
                            && target.wire_arena_id != arena_content
                            && target.cached_arena_id != arena_content
                    });
                    let donor = bgl.as_ref().and_then(|_| {
                        (0..pipeline.inners.len()).find(|&other| {
                            let donor = &pipeline.inners[other];
                            other != slot
                                && !donor.wire_borrowed
                                && donor.wire_arena_id == *base
                                && donor.wire_arena_depth_generation == vp.draw_depth_generation
                                && donor.wire_arena.is_some()
                                && donor.wire_arena_fallback_kind.is_none()
                        })
                    });
                    // A donor no viewport draws this frame (the Model view's
                    // slot while a sheet is shown) hands its arena over
                    // instead: a copy left a stale full arena behind it.
                    if let Some(donor) = donor.filter(|donor| bgl.is_some() && !slots.contains(donor)) {
                        let source = &mut pipeline.inners[donor];
                        let arena = source.wire_arena.take();
                        let mesh = source.wire_arena_mesh.take();
                        let blocks = std::mem::take(&mut source.gpu_block_wires);
                        let circles = std::mem::take(&mut source.gpu_circles);
                        let ellipses = std::mem::take(&mut source.gpu_ellipses);
                        let contributors = std::mem::take(&mut source.partition_contributors);
                        let analytic_slots = source.analytic_slots.take();
                        let handle_index = std::mem::take(&mut source.wire_handle_index);
                        let (depth, key, own) =
                            (source.partition_depth_generation, source.analytic_key, source.analytic_own);
                        source.wire_arena_id = u64::MAX;
                        source.cached_arena_id = u64::MAX;
                        source.cached_wire_id = u64::MAX;
                        source.analytic_key = u64::MAX;
                        // Its ranges over the arena would keep it alive after
                        // the new owner rebuilds it, as long as the donor
                        // keeps its uploads off the canvas.
                        source.forget_arena_ranges();
                        let target = &mut pipeline.inners[slot];
                        target.wire_arena = arena;
                        target.wire_arena_mesh = mesh;
                        target.wire_arena_fallback_kind = None;
                        target.wire_arena_id = *base;
                        target.wire_arena_depth_generation = vp.draw_depth_generation;
                        target.wire_borrowed = false;
                        target.gpu_block_wires = blocks;
                        target.gpu_circles = circles;
                        target.gpu_ellipses = ellipses;
                        target.partition_contributors = contributors;
                        target.partition_depth_generation = depth;
                        target.analytic_slots = analytic_slots;
                        target.analytic_key = key;
                        target.analytic_own = own;
                        target.wire_handle_index = handle_index;
                        if crate::perf::enabled() {
                            crate::perf_record!("[perf] arena-handover base={base} from_slot={donor}");
                        }
                    } else if let (Some(bgl), Some(donor)) = (bgl, donor) {
                        let started = crate::perf::enabled().then(iced::time::Instant::now);
                        let source = &pipeline.inners[donor];
                        let copy = source
                            .wire_arena
                            .as_ref()
                            .and_then(|arena| arena.duplicate(device, queue, &bgl));
                        // The mesh-edge arena goes along, so both patch forward.
                        let mesh = match source.wire_arena_mesh.as_ref() {
                            Some(arena) => arena.duplicate(device, queue, &bgl).map(Some),
                            None => Some(None),
                        };
                        // Its block, circle and ellipse uploads are the base's
                        // too when the patch reaches none of them: drawn from
                        // the same buffers, never written through this slot
                        // (no recorded slots), rebuilt here once touched.
                        let shared_analytic = !source.analytic_own && arena_patch.is_some_and(|(_, patch)| {
                            patch.changes.iter().all(|(handle, _)| {
                                !source.partition_contributors.contains(handle)
                                    && !patch.runs.get(handle).is_some_and(|run| {
                                        run.iter().any(crate::scene::pipeline::wire_arena::feeds_analytical_uploads)
                                    })
                            })
                        }) && source.partition_depth_generation == vp.draw_depth_generation;
                        let analytic = shared_analytic.then(|| {
                            (
                                std::sync::Arc::clone(&source.gpu_block_wires),
                                std::sync::Arc::clone(&source.gpu_circles),
                                std::sync::Arc::clone(&source.gpu_ellipses),
                                source.partition_contributors.clone(),
                                source.partition_depth_generation,
                                std::sync::Arc::clone(&source.wire_handle_index),
                            )
                        });
                        // Touched: copies of them, which the patch then writes.
                        let analytic_copy = (!shared_analytic
                            && !source.analytic_own
                            && source.partition_depth_generation == vp.draw_depth_generation)
                            .then(|| source.analytic_copy(device, queue))
                            .flatten()
                            .map(|copy| (copy, std::sync::Arc::clone(&source.wire_handle_index)));
                        if let (Some(copy), Some(mesh)) = (copy, mesh) {
                            let target = &mut pipeline.inners[slot];
                            target.wire_arena = Some(copy);
                            target.wire_arena_mesh = mesh;
                            target.wire_arena_fallback_kind = None;
                            target.wire_arena_id = *base;
                            target.wire_arena_depth_generation = vp.draw_depth_generation;
                            target.wire_borrowed = false;
                            match analytic {
                                Some((blocks, circles, ellipses, contributors, depth, index)) => {
                                    target.gpu_block_wires = blocks;
                                    target.gpu_circles = circles;
                                    target.gpu_ellipses = ellipses;
                                    target.partition_contributors = contributors;
                                    target.partition_depth_generation = depth;
                                    target.analytic_slots = None;
                                    target.wire_handle_index = index;
                                }
                                None => match analytic_copy {
                                    Some((copy, index)) => {
                                        target.install_analytic_copy(copy);
                                        target.wire_handle_index = index;
                                    }
                                    None => target.wire_arena_adopted = true,
                                },
                            }
                        }
                        if let Some(started) = started {
                            crate::perf_record!(
                                "[perf] arena-duplicate {:.1}ms base={base} from_slot={donor}",
                                crate::perf::elapsed_ms(Some(started))
                            );
                        }
                    }
                }
            }
            // A base-drawing slot whose arena owner freezes layers builds its
            // block, circle and ellipse uploads from the base: take them from
            // a slot that already did, instead of one copy per viewport.
            if base_wires.as_ref().is_some_and(|(base, _)| base.hidden.is_none()) {
                let want = arena_content ^ vp.draw_depth_generation.rotate_left(7) ^ 0xBA5E_0000;
                let slot = slots[i];
                if pipeline.inners[slot].analytic_key != want {
                    let donor = (0..pipeline.inners.len()).find(|&other| {
                        other != slot
                            && !pipeline.inners[other].analytic_own
                            && pipeline.inners[other].analytic_key == want
                    });
                    let stored = pipeline
                        .analytic_base
                        .as_ref()
                        .filter(|(key, _)| donor.is_none() && *key == want)
                        .map(|(_, uploads)| uploads.lists());
                    if let Some(lists) = stored {
                        let target = &mut pipeline.inners[slot];
                        (
                            target.gpu_block_wires,
                            target.gpu_circles,
                            target.gpu_ellipses,
                            target.partition_contributors,
                            target.partition_depth_generation,
                        ) = lists;
                        target.analytic_slots = None;
                        target.analytic_key = want;
                        target.analytic_own = false;
                    } else if let Some(donor) = donor {
                        let source = &pipeline.inners[donor];
                        let lists = (
                            Arc::clone(&source.gpu_block_wires),
                            Arc::clone(&source.gpu_circles),
                            Arc::clone(&source.gpu_ellipses),
                            source.partition_contributors.clone(),
                            source.partition_depth_generation,
                        );
                        let target = &mut pipeline.inners[slot];
                        (
                            target.gpu_block_wires,
                            target.gpu_circles,
                            target.gpu_ellipses,
                            target.partition_contributors,
                            target.partition_depth_generation,
                        ) = lists;
                        target.analytic_slots = None;
                        target.analytic_key = want;
                        target.analytic_own = false;
                    }
                }
            }
            // Another viewport of this frame uploaded this very fill set:
            // share its buffers (ten same-scale viewports uploaded 2967
            // hatches each, ~12 ms apiece, when only the wire owner counted).
            let hatch_shared = {
                let slot = slots[i];
                let target = &pipeline.inners[slot];
                let stale = target.cached_fill_mode != vp.fill_mode
                    || target
                        .cached_hatch_source
                        .as_ref()
                        .is_none_or(|source| !Arc::ptr_eq(source, &vp.hatches));
                let donor = stale
                    .then(|| {
                        slots[..i].iter().copied().find(|&other| {
                            let owner = &pipeline.inners[other];
                            other != slot
                                && owner.cached_fill_mode == vp.fill_mode
                                && owner
                                    .cached_hatch_source
                                    .as_ref()
                                    .is_some_and(|source| Arc::ptr_eq(source, &vp.hatches))
                        })
                    })
                    .flatten();
                donor.is_some_and(|donor| {
                    let (target, owner) = slot_and_owner(&mut pipeline.inners, slot, Some(donor));
                    owner.is_some_and(|owner| target.share_hatches_from(device, queue, owner))
                })
            };
            // Another viewport of this frame uploaded this very text over this
            // arena, though not the one whose arena this view draws: viewports
            // freezing the same layers show the same text, whichever layers
            // the first viewport freezes.
            let text_donor = {
                let target = &pipeline.inners[slots[i]];
                let stale = target.cached_arena_id != arena_content
                    || target
                        .cached_text_source
                        .as_ref()
                        .is_none_or(|source| !Arc::ptr_eq(source, &vp.text_verts));
                stale
                    .then(|| {
                        slots[..i].iter().copied().find(|&other| {
                            let donor = &pipeline.inners[other];
                            other != slots[i]
                                && Some(other) != owner_slot
                                && donor.cached_arena_id == arena_content
                                && donor
                                    .cached_text_source
                                    .as_ref()
                                    .is_some_and(|source| Arc::ptr_eq(source, &vp.text_verts))
                        })
                    })
                    .flatten()
                    .map(|donor| pipeline.inners[donor].text_buffers())
            };
            // Another viewport of this frame uploaded this very wipeout set
            // (and fill mode): draw its buffers.
            let wipeout_donor = {
                let target = &pipeline.inners[slots[i]];
                let stale = target.cached_fill_mode != vp.fill_mode
                    || target
                        .cached_wipeout_source
                        .as_ref()
                        .is_none_or(|source| !Arc::ptr_eq(source, &vp.wipeout_hatches));
                stale
                    .then(|| {
                        slots[..i].iter().copied().find(|&other| {
                            let owner = &pipeline.inners[other];
                            other != slots[i]
                                && owner.cached_fill_mode == vp.fill_mode
                                && owner
                                    .cached_wipeout_source
                                    .as_ref()
                                    .is_some_and(|source| Arc::ptr_eq(source, &vp.wipeout_hatches))
                        })
                    })
                    .flatten()
                    .map(|donor| pipeline.inners[donor].wipeout_buffers())
            };
            let (inner, arena_owner) = slot_and_owner(&mut pipeline.inners, slots[i], owner_slot);
            // A slot that drew a borrowed arena last frame and owns its content
            // now holds no arena of its own: build one.
            if inner.wire_borrowed && arena_owner.is_none() {
                inner.wire_borrowed = false;
                inner.cached_wire_id = u64::MAX;
                inner.cached_arena_id = u64::MAX;
            }
            if !headless {
                inner.sync_gpu_error_epoch();
            }
            // Do not latch rejected uploads as current content.
            let slot_errors_before = if headless {
                0
            } else {
                crate::scene::pipeline::gpu_errors_seen()
            };
            // Pipeline slots are addressed by list index, but off-canvas
            // viewports are dropped from the list — so a slot can be reused by a
            // DIFFERENT viewport across frames (e.g. the first viewport scrolls
            // off the canvas and the second slides into its slot). When that
            // happens every cache key below belongs to the previous occupant;
            // reset them so wires, text, hatches, meshes and Face3D all
            // re-upload for the new viewport instead of showing the previous
            // one's (differently frustum-culled) content — which otherwise makes
            // the surviving viewport's text/geometry vanish.
            if inner.slot_id != vp.instance_id {
                inner.slot_id = vp.instance_id;
                inner.slot_owner = self.scene_owner.clone();
                inner.forget_cached_keys();
            }
            let clip_size = placement.size;
            inner.viewport = Some(placement);
            inner.ensure_depth_texture(device, clip_size);
            if vp.show_viewcube {
                let viewcube_side = (crate::scene::VIEWCUBE_RENDER_PX.ceil() * scale)
                    .ceil()
                    .max(1.0) as u32;
                inner
                    .viewcube
                    .ensure_depth_texture(device, Size::new(viewcube_side, viewcube_side));
            } else {
                inner.viewcube.release_targets();
            }
            inner.upload_blit_uv(queue, placement.uv_offset, placement.uv_scale);
            // The halo stays behind other objects only where the frame is
            // cleared to a known plain colour.
            let plain = vp.background_image.is_none()
                && vp.live_map.is_none()
                && vp.environment_image.is_none()
                && vp.clip_boundary_ndc.is_empty()
                && !inner.skip_background
                && self.bg_color[3] >= 1.0;
            let [r, g, b, _] = self.bg_color;
            inner.upload_halo(
                queue,
                self.selection_color[3],
                self.selection_widen,
                self.selection_halo,
                self.selection_glow,
                plain.then_some([r, g, b]),
            );
            inner.upload_background_images(
                device,
                queue,
                vp.background_image.as_ref(),
                vp.environment_image.as_ref(),
            );
            // The scene works in logical pixels; an image background keeps
            // its size in device pixels.
            let mut uniforms = vp.uniforms;
            // The image's size and offset are in device pixels.
            for value in &mut uniforms.background_image_transform {
                *value /= scale.max(1e-3);
            }
            // The pixels of this frame's target per logical pixel.
            uniforms.pixel_scale[1] = scale.max(1e-3);
            inner.block_view = vp.arena_base
                .as_ref()
                .and_then(|base| base.draw_window)
                .filter(|_| !headless && uniforms.lineweight_scale.is_finite())
                .map(|window| window.draw_bounds(uniforms.lineweight_scale));
            inner.upload_uniforms(device, queue, &uniforms);
            inner.upload_live_map(device, queue, vp.live_map.as_deref(), &uniforms);
            inner.set_draw_order_share(queue, vp.draw_order_share);

            // ── Scene-render cache ────────────────────────────────────────
            // A pure cursor move — or any frame where the view, geometry,
            // selection and live preview are all unchanged — produces a
            // pixel-identical image. The resolve texture still holds it, so we
            // skip every geometry pass + the MSAA resolve (in `Pipeline::render`
            // via `skip_geometry`) and its per-frame O(N) scissor / LOD
            // recompute below, letting the frame reduce to a single blit. This
            // is the main fix for the per-mouse-move stall that scales with
            // drawing size. The ViewCube is excluded from the signature and
            // keeps updating in its own always-on pass, so cube hover still
            // tracks while the scene is cached.
            // Upload simple wire previews before checking the base-scene cache.
            // Their dedicated overlay pass can then follow a cached resolve
            // without making the resident geometry dirty on every cursor move.
            // Preview text (MOVE / COPY of annotation, text grips) rides the
            // same direct overlay; before, any glyph in the preview forced a
            // full re-render of the whole drawing on every cursor move.
            let preview_wires_preuploaded = (!vp.preview_wires.is_empty()
                || !vp.preview_text_verts.is_empty())
                && vp.preview_hatches.is_empty()
                && vp.clip_boundary_ndc.is_empty();
            if preview_wires_preuploaded {
                let Some(draw_depths) = vp.draw_depths.upgrade() else {
                    inner.render_sig = u64::MAX;
                    inner.skip_geometry = true;
                    continue;
                };
                inner.upload_preview_wires(device, queue, &vp.preview_wires[..], &draw_depths);
                inner.upload_preview_text(device, queue, &vp.preview_text_verts[..]);
                // The direct pass draws straight into `surface_dest`, so it
                // lines up with the cached scene only when that rectangle is
                // the whole pixel-aligned raster (not cropped off the window).
                // Block wires, circles, ellipses and glyphs have overlay
                // pipelines of their own, so they no longer force a full pass.
                inner.preview_overlay_direct = placement.surface_matches_raster()
                    && (inner
                        .gpu_preview_wires
                        .iter()
                        .any(|wire| wire.instance_count > 0)
                        || inner
                            .gpu_preview_block_wires
                            .iter()
                            .any(|wire| wire.instance_count > 0)
                        || inner
                            .gpu_preview_circles
                            .iter()
                            .any(|circle| circle.instance_count > 0)
                        || inner
                            .gpu_preview_ellipses
                            .iter()
                            .any(|ellipse| ellipse.instance_count > 0)
                        || !inner.text_preview_gpu.is_empty());
            } else {
                inner.preview_overlay_direct = false;
            }
            // Solids highlight in the halo mask too: a hover leaves the frame.
            let hover_changes_base = !vp.separate_wire_highlights;
            // The step the view draws its wires at and the levels of detail
            // ready for it: one that lands makes another frame. A view at
            // rest asks for the levels it lacks.
            let lod_step = lod_step(vp, clip_size, headless, || {
                inner.faces_among_wires(vp.wire_content_id, || vp.wires.upgrade())
            });
            let base_lod_choice = |inner: &crate::scene::pipeline::Pipeline,
                                   owner: Option<&crate::scene::pipeline::Pipeline>| {
                let source = if inner.wire_borrowed { owner } else { Some(inner) };
                source
                    .filter(|source| source.wire_arena_id == arena_content)
                    .and_then(|source| source.wire_arena.as_ref())
                    .map_or((0, Vec::new()), |arena| arena.lod_choice(lod_step, lod_now))
            };
            let base_lod_mark = |inner: &crate::scene::pipeline::Pipeline,
                                 owner: Option<&crate::scene::pipeline::Pipeline>| {
                base_lod_choice(inner, owner).0
            };
            let (base_mark, base_chosen) = base_lod_choice(inner, arena_owner);
            let lod_mark = inner.choose_block_lod(lod_step, lod_now) ^ base_mark;
            inner.block_lod.set_base_chosen(base_chosen);
            let lod_wires = || match &base_wires {
                Some((_, base)) => Some(Arc::clone(base)),
                None => vp.wires.upgrade(),
            };
            if let (Some(step), true) = (lod_step, vp.lod_resting) {
                lod_requests.push((slots[i], owner_slot, arena_content, lod_wires(), step));
            }
            let base_sig = render_signature(
                vp,
                &placement,
                inner.preview_overlay_direct,
                hover_changes_base,
            );
            let sig = base_sig ^ lod_mark;
            // REDRAW bypass: pin render_sig to force a full pass this frame
            // even if the signature is otherwise unchanged. The request is
            // one-shot per viewport (consumed by the builder that produced
            // this `ViewportData`), so this frame only.
            if vp.force_rasterize || inner.silhouettes_due() {
                inner.render_sig = u64::MAX;
            }
            let skip = settle_slot(
                &mut inner.render_sig,
                &mut inner.render_origin,
                sig,
                placement.origin_bits(),
                vp.navigating,
            );
            inner.skip_geometry = skip;
            if !skip && !vp.preview_wires.is_empty() && crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] preview-render full-scene=1 direct-overlay={} wires={}",
                    inner.preview_overlay_direct,
                    vp.preview_wires.len(),
                );
            }
            // Interaction LOD: skip the hatch draw this frame while navigating.
            inner.skip_hatch_frame = vp.skip_hatch;
            inner.skip_background = vp.skip_background;
            inner.points_alone = vp.points_alone;
            inner.occluded_edges = vp.occluded_edges;
            if skip {
                // The solids the halo mask rings: the frame is kept, so a
                // selection or hover change reaches them here.
                let hl_key = (Arc::as_ptr(&vp.meshes) as usize as u64, vp.selection_generation);
                if hl_key != inner.cached_highlight_key
                    || inner.cached_mesh_hover_generation != Some(vp.hover_generation)
                {
                    inner.update_mesh_highlight(
                        &vp.selected_handles,
                        &vp.hover_handles,
                        &vp.annotation_context_wires,
                        &vp.selected_annotation_context_wires,
                    );
                    inner.cached_highlight_key = hl_key;
                    inner.cached_mesh_hover_generation = Some(vp.hover_generation);
                }
                // The outlines of the selected and hovered objects are built
                // again for the zoom step the view rests at (they keep their
                // step while it moves): a kept frame takes them as well.
                let (selected_outline, hovered_outline) = annotation_sources_changed(inner, vp);
                if !hover_changes_base
                    && (inner.cached_hover_generation != Some(vp.hover_generation)
                        || selected_outline
                        || hovered_outline)
                {
                    let wires = match &base_wires {
                        Some((_, base)) => Some(Arc::clone(base)),
                        None => vp.wires.upgrade(),
                    };
                    if let (Some(wires), Some(depths)) = (wires, vp.draw_depths.upgrade()) {
                        let lent = arena_owner.filter(|_| inner.wire_borrowed).and_then(|owner| {
                            Some(crate::scene::pipeline::LentArena {
                                arena: owner.wire_arena.as_ref()?,
                                content_id: owner.wire_arena_id,
                                depth_generation: owner.wire_arena_depth_generation,
                            })
                        });
                        self.prepare_wire_highlights(inner, device, queue, vp, &wires, &depths, lent, arena_content);
                        inner.prepare_selection_hatches(device, queue, &vp.selection_hatches);
                        inner.prepare_halo_wires(device, queue, &vp.halo_wires, &depths);
                        inner.prepare_wire_highlight_overlay(device, true, true);
                    } else {
                        inner.prepare_wire_highlight_overlay(device, false, false);
                    }
                } else {
                    let hatches = inner.prepare_selection_hatches(device, queue, &vp.selection_hatches);
                    let halo = vp
                        .draw_depths
                        .upgrade()
                        .is_some_and(|depths| inner.prepare_halo_wires(device, queue, &vp.halo_wires, &depths));
                    inner.prepare_wire_highlight_overlay(device, vp.separate_wire_highlights, hatches || halo);
                }
                if vp.show_viewcube {
                    inner.viewcube.upload(
                        queue,
                        vp.cam_rotation,
                        vp.compass_rotation,
                        vp.hover_region,
                        vp.viewcube_opacity,
                        self.viewcube_text_color,
                    );
                }
                continue;
            }
            let Some(vp_wires) = vp.wires.upgrade() else {
                inner.render_sig = u64::MAX;
                inner.skip_geometry = true;
                continue;
            };
            let arena_wires: Arc<Vec<WireModel>> =
                base_wires.as_ref().map_or_else(|| Arc::clone(&vp_wires), |(_, wires)| Arc::clone(wires));
            let Some(draw_depths) = vp.draw_depths.upgrade() else {
                inner.render_sig = u64::MAX;
                inner.skip_geometry = true;
                continue;
            };
            let overlay = vp
                .arena_base
                .as_ref()
                .map_or((0, &[][..]), |base| (base.overlay_id, base.overlay.as_slice()));
            inner.note_see_through_wires(
                queue,
                [(arena_content, arena_wires.as_slice()), overlay],
                arena_patch.map(|(base, patch)| (*base, patch.as_ref())),
                &draw_depths,
                vp.draw_depth_generation,
            );
            // Third component is the *selected-set* signature (not
            // selection_generation, which also bumps on hover) so a rollover
            // doesn't re-upload the static hatch / face3d buffers.
            let cur_key = (vp.geometry_epoch, vp.camera_generation, vp.selected_sig);
            let fill_mode = vp.fill_mode;
            // 3D face fill requires *both* the doc-level FILLMODE *and* the
            // per-view Solid toggle. Hatches / wipeouts deliberately ignore
            // the view toggle so 2D fills stay on even when the user picks
            // the Wireframe overlay style.
            let face3d_fill_active = fill_mode && !vp.view_wireframe;
            let solid_fill_active = fill_mode && vp.show_2d_solid_fills;
            let view_dir_key = [
                vp.view_dir.x.to_bits(),
                vp.view_dir.y.to_bits(),
                vp.view_dir.z.to_bits(),
            ];
            let solid_visibility_key = if !solid_fill_active {
                0
            } else if inner.cached_solid_visibility.0 == vp.wire_content_id
                && inner.cached_solid_visibility.1 == view_dir_key
            {
                inner.cached_solid_visibility.2
            } else {
                crate::scene::pipeline::face3d_gpu::planar_solid_visibility_key(
                    &vp_wires,
                    vp.view_dir,
                )
            };
            inner.cached_solid_visibility =
                (vp.wire_content_id, view_dir_key, solid_visibility_key);
            memory_stage("before-fills");
            let fill_changed = inner.cached_fill_mode != fill_mode;
            let hatch_changed = inner
                .cached_hatch_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.hatches));
            let wipeout_changed = inner
                .cached_wipeout_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.wipeout_hatches));
            if hatch_changed || fill_changed {
                // Another viewport showing this very fill set (and fill mode)
                // uploaded it this frame: share its buffers.
                let shared = hatch_shared
                    || arena_owner
                        .filter(|owner| {
                            owner.cached_fill_mode == fill_mode
                                && owner
                                    .cached_hatch_source
                                    .as_ref()
                                    .is_some_and(|source| Arc::ptr_eq(source, &vp.hatches))
                        })
                        .is_some_and(|owner| inner.share_hatches_from(device, queue, owner));
                if !shared {
                    inner.upload_hatches(device, queue, if fill_mode { &vp.hatches[..] } else { &[] });
                }
                inner.cached_hatch_source = Some(Arc::clone(&vp.hatches));
                // LOD flags were copied from the owner's view: recompute.
                inner.hatch_lod_key = Default::default();
            }
            // An empty preview is a new list in every frame: no change.
            let preview_hatch_changed = inner
                .cached_preview_hatch_source
                .as_ref()
                .is_none_or(|source| {
                    !Arc::ptr_eq(source, &vp.preview_hatches)
                        && !(source.is_empty() && vp.preview_hatches.is_empty())
                });
            if preview_hatch_changed || fill_changed {
                inner.upload_preview_hatches(device, queue, &vp.preview_hatches[..]);
                inner.cached_preview_hatch_source = Some(Arc::clone(&vp.preview_hatches));
            }
            if wipeout_changed || fill_changed {
                match wipeout_donor {
                    Some(shared) => inner.share_wipeouts(shared),
                    None => inner.upload_wipeouts(
                        device,
                        queue,
                        if fill_mode {
                            &vp.wipeout_hatches[..]
                        } else {
                            &[]
                        },
                    ),
                }
                inner.cached_wipeout_source = Some(Arc::clone(&vp.wipeout_hatches));
            }
            inner.sync_images(
                device,
                queue,
                &vp.images,
                &vp.uniforms,
                [clip_size.width, clip_size.height],
                vp.content_viewport && vp.active,
            );
            if inner
                .cached_point_cloud_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.point_clouds))
            {
                inner.upload_point_clouds(device, queue, &vp.point_clouds);
                inner.cached_point_cloud_source = Some(Arc::clone(&vp.point_clouds));
            }
            // Relative to the eye, as the sprites are positioned.
            let eye = glam::DVec3::new(
                vp.uniforms.eye_high[0] as f64 + vp.uniforms.eye_low[0] as f64,
                vp.uniforms.eye_high[1] as f64 + vp.uniforms.eye_low[1] as f64,
                vp.uniforms.eye_high[2] as f64 + vp.uniforms.eye_low[2] as f64,
            );
            let clip: Vec<[f32; 4]> = vp
                .point_cloud_clip
                .iter()
                .map(|&[x, y, z, d]| {
                    let offset = glam::DVec3::new(x, y, z).dot(eye) + d;
                    [x as f32, y as f32, z as f32, offset as f32]
                })
                .collect();
            inner.set_point_cloud_view(queue, vp.point_cloud_light, &clip);
            // Glyphs can be baked after this slot's text last uploaded while
            // the text itself stays the same; the atlas follows on its own so
            // the new letters do not sample blank tiles (#4175).
            inner.sync_text_atlas(device, queue);
            memory_stage("before-text");
            let text_source_changed = inner
                .cached_text_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.text_verts));
            // A patch proves the text pass unchanged only when it applies to
            // the wire set this slot last uploaded.
            // Block text rides on the wires the arena draws (the shared base's
            // when the view has one): keyed on those.
            // Its instances bake the depths of the references placing it.
            let block_text_key = (
                base_wires.as_ref().map_or(0, |(base, _)| base.hidden_sig),
                vp.draw_depth_generation,
            );
            let block_text_changed = block_text_key != inner.cached_block_text_key
                || arena_content != inner.cached_arena_id
                    && arena_patch.is_none_or(|(base, patch)| {
                        *base != inner.cached_arena_id || patch.text_pass_changed
                    });
            if text_source_changed || block_text_changed {
                // The viewport whose arena this one draws uploaded the same
                // text this frame (same document text, same wire set).
                let shared = arena_owner
                    .filter(|owner| {
                        owner.cached_arena_id == arena_content
                            && owner
                                .cached_text_source
                                .as_ref()
                                .is_some_and(|source| Arc::ptr_eq(source, &vp.text_verts))
                    })
                    .map(crate::scene::pipeline::Pipeline::text_buffers)
                    .or(text_donor);
                match shared {
                    Some(text) => inner.share_text(text),
                    None => {
                        inner.upload_text(device, queue, &vp.text_verts);
                        if block_text_changed {
                            // A view freezing layers draws the base's block
                            // text without the objects it hides, as its plain
                            // text.
                            inner.upload_block_text(
                                device,
                                queue,
                                &arena_wires[..],
                                base_wires.as_ref().and_then(|(base, _)| base.hidden.as_deref()),
                                &draw_depths,
                            );
                        }
                    }
                }
                inner.cached_block_text_key = block_text_key;
            }
            // Advance the source key even when an ordinary wire patch leaves
            // both document text and block-instance text unchanged.
            inner.cached_text_source = Some(Arc::clone(&vp.text_verts));
            inner.cached_fill_mode = fill_mode;
            inner.cached_epoch = cur_key;
            // Face3D edge/fill buffers are world-space and selection-independent
            // (upload_face3d takes no selection input), so they only change with
            // the geometry or the 3D-fill toggle — never on a pan/orbit. Gating
            // on its category sources plus the stable wire content id avoids
            // rebuilding it when another entity category alone changes. Never
            // retain `vp.wires` here: Scene needs unique ownership to splice a
            // one-entity edit into the resident set.
            let face_pass_unchanged = vp.wire_patch.as_ref().is_some_and(|(base, patch)| {
                *base == inner.cached_face3d_key.0 && !patch.face_pass_changed
            });
            let face_source_changed = inner
                .cached_face3d_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.face3d_wires));
            let face_depth_changed = inner
                .cached_face3d_depth_source
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .is_none_or(|source| !Arc::ptr_eq(&source, &draw_depths));
            let face_wire_changed =
                inner.cached_face3d_key.0 != vp.wire_content_id && !face_pass_unchanged;
            let face_fill_mode_changed = face3d_fill_active != inner.cached_face3d_key.1;
            let solid_fill_mode_changed = solid_fill_active != inner.cached_face3d_key.2;
            let solid_visibility_changed = solid_visibility_key != inner.cached_face3d_key.3;
            if face_source_changed
                || face_depth_changed
                || face_wire_changed
                || face_fill_mode_changed
                || solid_fill_mode_changed
                || solid_visibility_changed
            {
                if crate::perf::enabled() {
                    crate::perf_record!(
                        "[perf] face3d-upload-gate patch_present={} face_pass_changed={} source_changed={} depth_changed={} wire_id_changed={} fill_mode_changed={} solid_mode_changed={} visibility_changed={}",
                        vp.wire_patch.is_some(),
                        vp.wire_patch
                            .as_ref()
                            .is_none_or(|(_, patch)| patch.face_pass_changed),
                        face_source_changed,
                        face_depth_changed,
                        face_wire_changed,
                        face_fill_mode_changed,
                        solid_fill_mode_changed,
                        solid_visibility_changed,
                    );
                }
                inner.upload_face3d(
                    device,
                    queue,
                    &vp.face3d_wires[..],
                    &vp_wires[..],
                    !face3d_fill_active,
                    solid_fill_active,
                    vp.view_dir,
                    &draw_depths,
                );
                inner.cached_face3d_source = Some(Arc::clone(&vp.face3d_wires));
                inner.cached_face3d_depth_source = Some(Arc::downgrade(&draw_depths));
            }
            inner.cached_face3d_key = (
                vp.wire_content_id,
                face3d_fill_active,
                solid_fill_active,
                solid_visibility_key,
            );
            // Wire buffers are world-space, so a camera move alone doesn't
            // change them — only the view_proj uniform (uploaded every frame).
            // Gate the upload on the wire content id instead of the camera tick:
            // the Model wire set is held static, so its id is unchanged across
            // camera moves and the vertex re-pack + GPU write is skipped. Kept
            // independent of the `cur_key` block so a preview/interim wire change
            // still uploads even when the camera didn't move.
            memory_stage("before-wire-upload");
            let split_upload = !headless
                && inner.cached_wire_id == u64::MAX
                && vp_wires.len() >= 100_000
                && split_cold_upload_enabled(device);
            if split_upload {
                // Retire copies for fills and glyphs while the CPU packs the
                // wire arena. The first draw still uses the same resources.
                queue.submit([]);
                memory_stage("after-text-submit");
            }
            if let Some(owner) = arena_owner.filter(|_| arena_content != inner.cached_arena_id) {
                // Borrow the owner's buffers; its own arena would be a copy.
                inner.wire_arena = None;
                inner.wire_arena_mesh = None;
                inner.wire_arena_fallback = std::sync::Arc::clone(&owner.wire_arena_fallback);
                inner.wire_arena_fallback_kind = owner.wire_arena_fallback_kind;
                inner.wire_arena_fallback_handles.clear();
                inner.wire_arena_id = u64::MAX;
                // A frozen-layer view's uploads are its own: built below
                // from the base instead.
                if owner.analytic_own {
                    // Keep this slot's own base uploads (shared from another
                    // slot drawing the base, see the top of the loop).
                    if inner.analytic_own {
                        inner.analytic_key = u64::MAX;
                    }
                } else {
                    inner.gpu_block_wires = std::sync::Arc::clone(&owner.gpu_block_wires);
                    inner.gpu_circles = std::sync::Arc::clone(&owner.gpu_circles);
                    inner.gpu_ellipses = std::sync::Arc::clone(&owner.gpu_ellipses);
                    inner.analytic_key = owner.analytic_key;
                }
                inner.analytic_own = false;
                inner.wire_handle_index = std::sync::Arc::clone(&owner.wire_handle_index);
                inner.wire_cull_key = (u64::MAX, 0, 0, 0);
                inner.wire_borrowed = true;
                inner.cached_wire_id = vp.wire_content_id;
                inner.cached_arena_id = arena_content;
                if crate::perf::enabled() {
                    crate::perf_record!("[perf] wire arena-borrow content_id={}", vp.wire_content_id);
                }
            } else if arena_content != inner.cached_arena_id {
                inner.wire_borrowed = false;
                // Persistent per-entity wire arena (OCS_WIRE_GPU_PATCH): patch
                // just the changed entities' instance slabs instead of rebuilding
                // the whole wire buffer. Only for the scissor-free, mesh-free
                // (single-batch) Model set; scissored paper viewports and mixed
                // 2D/3D sets fall through to the shared batched path below.
                let mut arena_served = false;
                let _perf = crate::perf::enabled();
                let _t0 = iced::time::Instant::now();
                let mut _patched = false;
                // Storage arenas preserve the existing per-slot fast path.
                // Packed arenas start only after the first edit (cold-open keeps
                // the exact-sized shared buffer), and one slot owns each shared
                // content id so split panes do not duplicate 1.5× headroom.
                let packed_arena_owner = self.viewports[..i]
                    .iter()
                    .all(|other| arena_content_of(other) != arena_content);
                let use_wire_arena = crate::scene::wire_gpu_patch_enabled()
                    && (inner.wire_const_bgl.is_some()
                        || ((arena_patch.is_some() || inner.wire_arena_id != u64::MAX)
                            && packed_arena_owner));
                if use_wire_arena {
                    use crate::scene::pipeline::wire_arena::{
                        self, PersistentWireArena as WireArena,
                    };
                    // A slot holding no arena yet takes one built ahead for
                    // this patch's base, so the patch brings it forward instead
                    // of the whole content being built here (edits made
                    // between a sheet's preparation and its first frame).
                    // Only the arena comes from there: what the slot derives from
                    // the wires (fills of curves and blocks, the handle index)
                    // is built in full below, never patched from nothing.
                    let mut adopted = std::mem::take(&mut inner.wire_arena_adopted);
                    if inner.wire_arena.is_none() && inner.wire_const_bgl.is_some() {
                        if let Some((base, _)) = arena_patch {
                            if let Some(arena) =
                                pipeline.arena_pool.take(*base, vp.draw_depth_generation)
                            {
                                inner.wire_arena = Some(arena);
                                inner.wire_arena_id = *base;
                                inner.wire_arena_depth_generation = vp.draw_depth_generation;
                                adopted = true;
                            }
                        }
                    }
                    let const_bgl = inner.wire_const_bgl.as_ref();
                    // A full draw-depth rebuild moves every label, which a patch
                    // of the changed entities alone would leave stale.
                    let base_ok = inner.wire_arena_depth_generation == vp.draw_depth_generation
                        && arena_patch.is_some_and(|(base, patch)| {
                            inner.wire_arena_id == *base && !patch.changes.is_empty()
                        });
                    let patch = arena_patch.map(|(_, patch)| patch);
                    if _perf {
                        crate::perf_record!(
                            "[perf] arena-base ok={} held={} patch={:?} changes={} index={i} based={}",
                            base_ok,
                            inner.wire_arena_id,
                            arena_patch.map(|(base, _)| *base),
                            patch.map_or(0, |p| p.changes.len()),
                            vp.arena_base.is_some(),
                        );
                    }

                    // Split only changed runs on a patch. The previous path
                    // scanned/parses all resident wires repeatedly here even
                    // though WireArena emits just one changed entity.
                    let mut regular_changed: rustc_hash::FxHashMap<
                        document::Handle,
                        Vec<&crate::scene::WireModel>,
                    > = rustc_hash::FxHashMap::default();
                    let mut mesh_changed: rustc_hash::FxHashMap<
                        document::Handle,
                        Vec<&crate::scene::WireModel>,
                    > = rustc_hash::FxHashMap::default();
                    if let Some(patch) = patch {
                        for &(handle, _) in patch.changes.iter() {
                            let run = patch
                                .runs
                                .get(&handle)
                                .map(|wires| wires.as_slice())
                                .unwrap_or(&[]);
                            let (regular, mesh) = wire_arena::split_wires(run);
                            regular_changed.insert(handle, regular);
                            mesh_changed.insert(handle, mesh);
                        }
                    }
                    let fallback_touched = |mesh_edge: bool| {
                        patch.is_none_or(|patch| {
                            patch.changes.iter().any(|(handle, _)| {
                                inner.wire_arena_fallback_handles.contains(handle)
                                    || if mesh_edge {
                                        mesh_changed.get(handle).is_some_and(|run| !run.is_empty())
                                    } else {
                                        regular_changed
                                            .get(handle)
                                            .is_some_and(|run| !run.is_empty())
                                    }
                            })
                        })
                    };
                    // Snapshot before any arena allocation, so a rejected
                    // upload cannot claim this content id below.
                    let arena_errors_before = crate::scene::pipeline::gpu_errors_seen();
                    // The retained ranges belong to this exact patch base and camera.
                    // Limit validation to small edits so bulk changes take one scan.
                    let mut reuse_cull = arena_patch.and_then(|(base, patch)| {
                        if !base_ok
                            || patch.changes.len() > 64
                            || inner.wire_cull_key
                                != (*base, camera_view_key(vp), clip_size.width, clip_size.height)
                        {
                            return None;
                        }
                        // Refitting projection depth can leave the camera generation unchanged.
                        let view = wire_arena::WireCullView::new(
                            vp.uniforms.view_rot,
                            eye,
                            clip_size.width,
                            clip_size.height,
                        );
                        (inner.wire_cull_view == Some(view)).then_some(view)
                    });
                    let reg_ok = base_ok
                        && if let Some(arena) = inner.wire_arena.as_mut() {
                            let patch = patch.unwrap();
                            arena.patch(
                                queue,
                                &patch.changes,
                                &regular_changed,
                                patch.new_handles_are_suffix,
                                patch.preserve_hidden,
                                &draw_depths,
                                &mut reuse_cull,
                            )
                        } else {
                            inner.wire_arena_fallback_kind == Some(false)
                                && !fallback_touched(false)
                        };
                    let mesh_ok = base_ok
                        && if let Some(arena) = inner.wire_arena_mesh.as_mut() {
                            let patch = patch.unwrap();
                            arena.patch(
                                queue,
                                &patch.changes,
                                &mesh_changed,
                                patch.new_handles_are_suffix,
                                patch.preserve_hidden,
                                &draw_depths,
                                &mut reuse_cull,
                            )
                        } else {
                            inner.wire_arena_fallback_kind == Some(true) && !fallback_touched(true)
                        };
                    if !reg_ok || !mesh_ok {
                        // Initial upload or a patch that outgrew arena capacity:
                        // only then pay the full regular/mesh split.
                        let (regular, mesh) = wire_arena::split_wires(&arena_wires);
                        if !reg_ok {
                            inner.wire_arena = pipeline
                                .arena_pool
                                .take(arena_content, vp.draw_depth_generation)
                                .or_else(|| {
                                    // A rejected patch may already have changed the CPU
                                    // mirror. Only compare with an untouched full build.
                                    let previous = (vp.reuse_visibility_buffers
                                        && arena_patch.is_none()
                                        && const_bgl.is_some()
                                        && inner.wire_arena_id != u64::MAX
                                        && inner.wire_arena_depth_generation
                                            == vp.draw_depth_generation)
                                        .then(|| inner.wire_arena.take())
                                        .flatten();
                                    WireArena::build_reusing(
                                        device,
                                        queue,
                                        &regular,
                                        &draw_depths,
                                        const_bgl,
                                        false,
                                        previous,
                                    )
                                });
                            if inner.wire_arena.is_none() && !regular.is_empty() {
                                inner.wire_arena_fallback = std::sync::Arc::new(
                                    crate::scene::pipeline::WireGpu::from_run_refs(
                                        device,
                                        queue,
                                        &regular,
                                        &draw_depths,
                                        false,
                                        const_bgl,
                                    ),
                                );
                                inner.wire_arena_fallback_kind = Some(false);
                                inner.wire_arena_fallback_handles = regular
                                    .iter()
                                    .filter_map(|wire| {
                                        wire.name.parse::<u64>().ok().map(document::Handle::new)
                                    })
                                    .collect();
                            } else if inner.wire_arena_fallback_kind == Some(false) {
                                inner.wire_arena_fallback = std::sync::Arc::new(Vec::new());
                                inner.wire_arena_fallback_kind = None;
                                inner.wire_arena_fallback_handles.clear();
                            }
                        }
                        if !mesh_ok {
                            inner.wire_arena_mesh = WireArena::build(
                                device,
                                queue,
                                &mesh,
                                &draw_depths,
                                const_bgl,
                                true,
                            );
                            if inner.wire_arena_mesh.is_none() && !mesh.is_empty() {
                                inner.wire_arena_fallback = std::sync::Arc::new(
                                    crate::scene::pipeline::WireGpu::from_run_refs(
                                        device,
                                        queue,
                                        &mesh,
                                        &draw_depths,
                                        true,
                                        const_bgl,
                                    ),
                                );
                                inner.wire_arena_fallback_kind = Some(true);
                                inner.wire_arena_fallback_handles = mesh
                                    .iter()
                                    .filter_map(|wire| {
                                        wire.name.parse::<u64>().ok().map(document::Handle::new)
                                    })
                                    .collect();
                            } else if inner.wire_arena_fallback_kind == Some(true) {
                                inner.wire_arena_fallback = std::sync::Arc::new(Vec::new());
                                inner.wire_arena_fallback_kind = None;
                                inner.wire_arena_fallback_handles.clear();
                            }
                        }
                    }
                    _patched = reg_ok && mesh_ok;

                    let regular_ready =
                        inner.wire_arena.is_some() || inner.wire_arena_fallback_kind == Some(false);
                    let mesh_ready = inner.wire_arena_mesh.is_some()
                        || inner.wire_arena_fallback_kind == Some(true);
                    if regular_ready
                        && mesh_ready
                        && (inner.wire_arena.is_some() || inner.wire_arena_mesh.is_some())
                    {
                        if _patched
                            && reuse_cull.is_some()
                            && crate::scene::pipeline::gpu_errors_seen() == arena_errors_before
                        {
                            inner.wire_cull_key.0 = arena_content;
                            if _perf {
                                crate::perf_record!("[perf] wire-cull reused after patch");
                            }
                        } else {
                            let mut gpus = if inner.wire_arena_fallback_kind == Some(false) {
                                inner.wire_arena_fallback.as_ref().clone()
                            } else {
                                inner
                                    .wire_arena
                                    .as_ref()
                                    .map(WireArena::wire_gpus)
                                    .unwrap_or_default()
                            };
                            if inner.wire_arena_fallback_kind == Some(true) {
                                gpus.extend(inner.wire_arena_fallback.iter().cloned());
                            } else if let Some(arena) = inner.wire_arena_mesh.as_ref() {
                                gpus.extend(arena.wire_gpus());
                            }
                            inner.gpu_wires = std::sync::Arc::new(gpus);
                        }
                        // Retain analytical uploads when a patch changes neither
                        // their contributors nor their baked draw depths.
                        let analytical_untouched = _patched
                            && !adopted
                            && !inner.analytic_own
                            && inner.partition_depth_generation == vp.draw_depth_generation
                            && patch.is_some_and(|patch| {
                                patch.changes.iter().all(|(handle, _)| {
                                    !inner.partition_contributors.contains(handle)
                                        && !patch.runs.get(handle).is_some_and(|run| {
                                            run.iter().any(wire_arena::feeds_analytical_uploads)
                                        })
                                })
                            });
                        // A move leaves how many analytical instances an object has
                        // unchanged, only their values: write the new values over the
                        // old ones instead of rebuilding every block, circle and ellipse
                        // buffer. Anything else falls through to the full rebuild.
                        let mut patched_in_place = false;
                        if !analytical_untouched
                            && _patched
                            && !adopted
                            && !inner.analytic_own
                            && crate::scene::pipeline::analytic_patch_enabled()
                        {
                            if let Some(patch) = patch {
                                let t_in_place = _perf.then(iced::time::Instant::now);
                                match inner.patch_analytic_in_place(
                                    queue,
                                    patch,
                                    &draw_depths,
                                    vp.draw_depth_generation,
                                ) {
                                    Ok(edits) => {
                                        patched_in_place = true;
                                        if let Some(started) = t_in_place {
                                            crate::perf_record!(
                                                "[perf] analytic-patch in-place edits={edits} {:.1}ms",
                                                started.elapsed().as_secs_f64() * 1000.0
                                            );
                                        }
                                    }
                                    Err(reason) => {
                                        if _perf {
                                            crate::perf_record!(
                                                "[perf] analytic-patch rebuild reason={reason}"
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        let analytical_untouched = analytical_untouched || patched_in_place;
                        let t_part = _perf.then(iced::time::Instant::now);
                        let partitioned = (!analytical_untouched)
                            .then(|| wire_arena::partition_wires(&arena_wires, &draw_depths));
                        let part_ms = t_part.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
                        let t_blk = _perf.then(iced::time::Instant::now);
                        let mut blk_ms = 0.0f64;
                        let mut curve_ms = 0.0f64;
                        // `None` means the three uploads this slot holds are
                        // still the answer, so they are left alone.
                        if let Some(partitioned) = &partitioned {
                            memory_stage("before-block-upload");
                            if split_upload {
                                // Start the wire copies before packing block
                                // definitions. Submitting also reclaims staging
                                // from any earlier submission that has finished.
                                queue.submit([]);
                                memory_stage("after-arena-submit");
                            }
                            let track = crate::scene::pipeline::analytic_patch_enabled();
                            let (block_gpus, block_tracking) = if track {
                                inner.upload_block_wires_tracked(
                                    device,
                                    queue,
                                    &partitioned.instanced,
                                    &draw_depths,
                                    &mut pipeline.block_geometry,
                                )
                            } else {
                                (
                                    inner.upload_block_wires(
                                        device,
                                        queue,
                                        &partitioned.instanced,
                                        &draw_depths,
                                        &mut pipeline.block_geometry,
                                    ),
                                    None,
                                )
                            };
                            inner.gpu_block_wires = std::sync::Arc::new(block_gpus);
                            memory_stage("after-block-upload");
                            blk_ms = t_blk.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
                            let t_curve = _perf.then(iced::time::Instant::now);
                            let (circle_gpus, circle_slots) = if track {
                                inner.upload_circles_tracked(
                                    device,
                                    queue,
                                    &partitioned.circle_instances,
                                    &partitioned.circle_owners,
                                )
                            } else {
                                (
                                    inner.upload_circles_from_instances(
                                        device,
                                        queue,
                                        &partitioned.circle_instances,
                                    ),
                                    Vec::new(),
                                )
                            };
                            inner.gpu_circles = std::sync::Arc::new(circle_gpus);
                            let (ellipse_gpus, ellipse_slots) = if track {
                                inner.upload_ellipses_tracked(
                                    device,
                                    queue,
                                    &partitioned.ellipse_instances,
                                    &partitioned.ellipse_owners,
                                )
                            } else {
                                (
                                    inner.upload_ellipses_from_instances(
                                        device,
                                        queue,
                                        &partitioned.ellipse_instances,
                                    ),
                                    Vec::new(),
                                )
                            };
                            inner.gpu_ellipses = std::sync::Arc::new(ellipse_gpus);
                            inner.record_analytic_slots(
                                block_tracking,
                                circle_slots,
                                ellipse_slots,
                                vp.draw_depth_generation,
                            );
                            inner
                                .partition_contributors
                                .clone_from(&partitioned.contributors);
                            inner.partition_depth_generation = vp.draw_depth_generation;
                            curve_ms = t_curve.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
                        }
                        if _perf {
                            // Report counts only when partitioning ran.
                            match &partitioned {
                                Some(partitioned) => crate::perf_record!(
                                    "[perf] arena-post partition={part_ms:.1}ms \
blocks={blk_ms:.1}ms curves={curve_ms:.1}ms skipped=false wires={} instanced={} \
circles={} ellipses={}",
                                    vp_wires.len(),
                                    partitioned.instanced.len(),
                                    partitioned.circle_instances.len(),
                                    partitioned.ellipse_instances.len(),
                                ),
                                None => crate::perf_record!(
                                    "[perf] arena-post skipped=true wires={} \
retained_contributors={}",
                                    vp_wires.len(),
                                    inner.partition_contributors.len(),
                                ),
                            }
                        }
                        inner.analytic_key =
                            arena_content ^ vp.draw_depth_generation.rotate_left(7) ^ 0xBA5E_0000;
                        inner.analytic_own = false;
                        if _patched && !adopted && !patch.is_some_and(|patch| patch.rebuild_handle_index) {
                            wire_arena::patch_handle_index(
                                &mut inner.wire_handle_index,
                                &patch.unwrap().index_edits,
                            );
                        } else {
                            inner.wire_handle_index = wire_arena::build_handle_index(&arena_wires[..]);
                        }
                        // Only claim the content id when the device accepted
                        // the upload; otherwise the slot believes it holds this
                        // content and never rebuilds it.
                        inner.wire_arena_id =
                            if crate::scene::pipeline::gpu_errors_seen() == arena_errors_before {
                                arena_content
                            } else {
                                u64::MAX
                            };
                        inner.wire_arena_depth_generation = vp.draw_depth_generation;
                        arena_served = true;
                    } else {
                        inner.wire_arena = None;
                        inner.wire_arena_mesh = None;
                        inner.wire_arena_fallback = std::sync::Arc::new(Vec::new());
                        inner.wire_arena_fallback_kind = None;
                        inner.wire_arena_fallback_handles.clear();
                        inner.wire_arena_id = u64::MAX;
                    }
                } else if inner.wire_const_bgl.is_none() {
                    // This packed slot is no longer the owner of its shared
                    // content. Drop stale arena state before the shared-cache
                    // buffer is installed; otherwise the camera-cull refresh
                    // below could resurrect its old draw ranges.
                    inner.wire_arena = None;
                    inner.wire_arena_mesh = None;
                    inner.wire_arena_fallback = std::sync::Arc::new(Vec::new());
                    inner.wire_arena_fallback_kind = None;
                    inner.wire_arena_fallback_handles.clear();
                    inner.wire_arena_id = u64::MAX;
                }
                // Share one copy of the resident wire buffers across every slot
                // (and every pane — one MultiPipeline backs them all) rendering
                // this content id: build on a cache miss, then hand out Arc
                // clones. Two paper viewports showing the same model, or four
                // Model tiles, upload the wire vertices once between them.
                // `.cloned()` releases the immutable cache borrow before the
                // miss branch takes a mutable one.
                if !arena_served {
                    let cached = pipeline.wire_buffer_cache.get(&vp.wire_content_id).cloned();
                    let built = match cached {
                        Some(entry) => entry,
                        None => {
                            // Release superseded buffers before allocating replacements.
                            // Other panes retain their own references to shared geometry.
                            inner.gpu_wires = std::sync::Arc::new(Vec::new());
                            inner.gpu_block_wires = std::sync::Arc::new(Vec::new());
                            inner.gpu_circles = std::sync::Arc::new(Vec::new());
                            inner.gpu_ellipses = std::sync::Arc::new(Vec::new());
                            let held_before = pipeline.wire_buffer_cache.len();
                            pipeline.wire_buffer_cache.retain(|_, (w, b, _, c, e)| {
                                std::sync::Arc::strong_count(w) > 1
                                    || std::sync::Arc::strong_count(b) > 1
                                    || std::sync::Arc::strong_count(c) > 1
                                    || std::sync::Arc::strong_count(e) > 1
                            });
                            if _perf {
                                crate::perf_record!(
                                    "[perf] wire-cache evicted={} held={}",
                                    held_before - pipeline.wire_buffer_cache.len(),
                                    pipeline.wire_buffer_cache.len(),
                                );
                            }
                            let t_upload = _perf.then(iced::time::Instant::now);
                            let errors_before = crate::scene::pipeline::gpu_errors_seen();
                            let entry = inner.build_wire_buffers(
                                device,
                                queue,
                                &vp_wires[..],
                                &draw_depths,
                                &mut pipeline.block_geometry,
                            );
                            if let Some(start) = t_upload {
                                crate::perf_record!(
                                    "[perf] wire-upload {:.1}ms wires={} content_id={}",
                                    start.elapsed().as_secs_f64() * 1000.0,
                                    vp_wires.len(),
                                    vp.wire_content_id,
                                );
                            }

                            // Buffers the device rejected are still `Buffer`s.
                            // Cached under a content id that keeps matching,
                            // they render nothing for the rest of the session
                            // and nothing ever rebuilds them. Draw the degraded
                            // frame, but let the next one try again.
                            if crate::scene::pipeline::gpu_errors_seen() == errors_before {
                                pipeline
                                    .wire_buffer_cache
                                    .insert(vp.wire_content_id, entry.clone());
                            }
                            entry
                        }
                    };
                    inner.gpu_wires = built.0;
                    inner.gpu_block_wires = built.1;
                    inner.wire_handle_index = built.2;
                    inner.gpu_circles = built.3;
                    inner.gpu_ellipses = built.4;
                } // end !arena_served
                inner.cached_wire_id = vp.wire_content_id;
                inner.cached_arena_id = arena_content;
                if _perf {
                    let gi: u32 = inner.gpu_wires.iter().map(|w| w.instance_count).sum();
                    let bi: u32 = inner.gpu_block_wires.iter().map(|w| w.instance_count).sum();
                    let outcome = if !arena_served {
                        "shared-fullupload"
                    } else if _patched {
                        "arena-patch"
                    } else if inner.wire_arena_fallback_kind.is_some() {
                        "arena-hybrid"
                    } else {
                        "arena-build"
                    };
                    crate::perf_record!(
                        "[perf] wire {:>7.1}ms  {:<18} wires={} gpu_instances={} block_instances={}",
                        _t0.elapsed().as_secs_f64() * 1000.0,
                        outcome,
                        vp_wires.len(),
                        gi,
                        bi,
                    );
                }
            }
            let lent = arena_owner.filter(|_| inner.wire_borrowed).and_then(|owner| {
                Some(crate::scene::pipeline::LentArena {
                    arena: owner.wire_arena.as_ref()?,
                    content_id: owner.wire_arena_id,
                    depth_generation: owner.wire_arena_depth_generation,
                })
            });
            let glyph_layout = inner.point_glyph_bgl.clone();
            inner.points.prepare(
                device,
                queue,
                &glyph_layout,
                &mut pipeline.point_buffers,
                &vp.points,
                (&draw_depths, vp.draw_depth_generation),
            );
            memory_stage("after-wire-upload");
            // Batched solid meshes stay resident while unrelated entity
            // categories change.
            // Only a wireframe draws them by their place in the order.
            let moved_in_order = vp.view_wireframe
                && inner.meshes_moved_in_order(&vp.meshes, &vp.mesh_orders);
            if moved_in_order {
                pipeline.mesh_batch_cache.remove(&(Arc::as_ptr(&vp.meshes) as usize));
            }
            if moved_in_order
                || inner
                    .cached_mesh_source
                    .as_ref()
                    .is_none_or(|source| !Arc::ptr_eq(source, &vp.meshes))
            {
                let patched = !moved_in_order && vp.wire_patch.as_ref().is_some_and(|(previous, patch)| {
                    *previous == inner.cached_mesh_content_id
                        && inner.patch_mesh_batch(
                            device,
                            queue,
                            &vp.meshes,
                            &vp.mesh_orders,
                            &patch.changes,
                            &mut pipeline.mesh_batch_cache,
                        )
                });
                if !patched {
                    inner.upload_mesh_batch(
                        device,
                        queue,
                        &vp.meshes,
                        &vp.mesh_orders,
                        &mut pipeline.mesh_batch_cache,
                    );
                }
                inner.cached_mesh_source = Some(Arc::clone(&vp.meshes));
            }
            inner.cached_mesh_content_id = vp.wire_content_id;
            inner.select_mesh_lods();
            if vp.full_mesh_detail {
                inner.draw_full_mesh_detail();
            }
            let (selected_annotation_changed, annotation_context_changed) =
                annotation_sources_changed(inner, vp);
            // Selection / hover highlight overlay — tinted copies of just the
            // picked solids, rebuilt only when the highlight set (or geometry)
            // changes. Drawn over the static batch so the base never re-packs.
            let hl_key = (
                Arc::as_ptr(&vp.meshes) as usize as u64,
                vp.selection_generation,
            );
            if hl_key != inner.cached_highlight_key
                || inner.cached_mesh_hover_generation != Some(vp.hover_generation)
                || selected_annotation_changed
                || annotation_context_changed
            {
                inner.update_mesh_highlight(
                    &vp.selected_handles,
                    &vp.hover_handles,
                    &vp.annotation_context_wires,
                    &vp.selected_annotation_context_wires,
                );
                inner.cached_highlight_key = hl_key;
                inner.cached_mesh_hover_generation = Some(vp.hover_generation);
            }
            // After the solids: their edges go into the mask of their faces.
            self.prepare_wire_highlights(inner, device, queue, vp, &arena_wires, &draw_depths, lent, arena_content);
            inner.prepare_selection_hatches(device, queue, &vp.selection_hatches);
            inner.prepare_halo_wires(device, queue, &vp.halo_wires, &draw_depths);
            inner.prepare_wire_highlight_overlay(device, vp.separate_wire_highlights, true);
            // Live overlay (command preview / interim / grip drag) — small and
            // refreshed every frame it's present, so a drag never re-uploads
            // the resident base wire buffer.
            if !preview_wires_preuploaded {
                inner.upload_preview_wires(device, queue, &vp.preview_wires[..], &draw_depths);
                inner.upload_preview_text(device, queue, &vp.preview_text_verts[..]);
            }
            // Cull / scissor / LOD project AABBs relative-to-eye (matching the
            // GPU's RTE path) so the math stays precise at UTM-scale coords.
            let view_rot = vp.uniforms.view_rot;
            let eye = glam::DVec3::new(
                vp.uniforms.eye_high[0] as f64 + vp.uniforms.eye_low[0] as f64,
                vp.uniforms.eye_high[1] as f64 + vp.uniforms.eye_low[1] as f64,
                vp.uniforms.eye_high[2] as f64 + vp.uniforms.eye_low[2] as f64,
            );
            inner.points.cull(&vp.points, view_rot, eye, [clip_size.width, clip_size.height]);
            let silhouette_enabled =
                vp.display_silhouette && (vp.view_wireframe || vp.show_3d_edges);
            let silhouette_min =
                crate::scene::pipeline::silhouette_min_size(vp.uniforms.world_per_pixel, &vp.uniforms.view_rot);
            let silhouette_region = crate::scene::pipeline::SilhouetteRegion::new(&view_rot, eye);
            let silhouette_key = (
                Arc::as_ptr(&vp.meshes) as usize,
                vp.wire_content_id,
                vp.view_dir.to_array().map(f32::to_bits),
                silhouette_min.to_bits(),
                crate::scene::pipeline::SilhouetteRegion::key(silhouette_region),
                silhouette_enabled,
            );
            inner.update_silhouettes(
                device,
                queue,
                if silhouette_enabled { &vp.meshes[..] } else { &[] },
                silhouette_key,
                vp.view_dir,
                silhouette_min,
                silhouette_region,
                !headless,
            );
            inner.upload_clip_boundary(device, queue, &vp.clip_boundary_ndc);
            let hatch_lod_key = (
                Arc::as_ptr(&vp.hatches) as usize,
                camera_view_key(vp),
                clip_size.width,
                clip_size.height,
                fill_mode,
            );
            if inner.hatch_lod_key != hatch_lod_key {
                inner.compute_hatch_lod(queue, view_rot, eye, clip_size.width, clip_size.height);
                inner.hatch_lod_key = hatch_lod_key;
            }
            let wipeout_lod_key = (
                Arc::as_ptr(&vp.wipeout_hatches) as usize,
                camera_view_key(vp),
                clip_size.width,
                clip_size.height,
                fill_mode,
            );
            if inner.wipeout_lod_key != wipeout_lod_key {
                inner.compute_wipeout_lod(view_rot, eye, clip_size.width, clip_size.height);
                inner.wipeout_lod_key = wipeout_lod_key;
            }
            memory_stage("before-overlay");
            // Over a shared base, the block, circle and ellipse uploads come
            // from the base (shared with the slots drawing it), or for a view
            // freezing layers from its own set, which leaves those out.
            let mut overlay_analytical = false;
            if let Some((base, _)) = base_wires.as_ref() {
                let own = base.hidden.is_some();
                let base_want = arena_content ^ vp.draw_depth_generation.rotate_left(7) ^ 0xBA5E_0000;
                let want = if own {
                    vp.wire_content_id ^ base.hidden_sig.rotate_left(29) ^ vp.draw_depth_generation.rotate_left(7) ^ 0x0E11
                } else {
                    base_want
                };
                // A view freezing layers draws a copy of the base's
                // placements with its frozen objects hidden: the block
                // geometry stays the base's. The copy depends on the base and
                // the objects hidden alone, not on the view's scale: views
                // hiding the same objects draw the one the first of them made.
                let from_base = hidden_placements_key(arena_content, vp.draw_depth_generation, base.hidden_sig);
                let made = base
                    .hidden
                    .as_ref()
                    .filter(|_| inner.analytic_key != from_base && crate::scene::pipeline::analytic_patch_enabled())
                    .and_then(|_| pipeline.hidden_placements.get(&from_base))
                    .and_then(crate::scene::pipeline::HiddenPlacements::upgrade);
                if let Some(lists) = made {
                    (
                        inner.gpu_block_wires,
                        inner.gpu_circles,
                        inner.gpu_ellipses,
                        inner.partition_contributors,
                        inner.partition_depth_generation,
                    ) = lists;
                    // Only the slot that made the copy writes into it.
                    inner.analytic_slots = None;
                    inner.analytic_key = from_base;
                    inner.analytic_own = true;
                }
                let base_unshared = pipeline.analytic_base_unshared == Some(base_want);
                if let Some(hidden) = base.hidden.as_ref().filter(|_| {
                    inner.analytic_key != from_base
                        && !base_unshared
                        && crate::scene::pipeline::analytic_patch_enabled()
                }) {
                    // A borrowed slot has the buffers, but the owner holds the
                    // placement map. Calling take_analytic on the borrower
                    // marked even a shareable base as unusable, bypassing the
                    // windowed overlay on all subsequent visits.
                    let needs_base = pipeline
                        .analytic_base
                        .as_ref()
                        .is_none_or(|(key, _)| *key != base_want);
                    let borrowed = arena_owner
                        .filter(|_| needs_base && inner.wire_borrowed)
                        .and_then(|owner| {
                            owner.copy_base_placements(
                                device,
                                queue,
                                base_want,
                                vp.draw_depth_generation,
                            )
                        });
                    if borrowed.is_some() && crate::perf::enabled() {
                        crate::perf_record!("[perf] analytic-from-owner hidden={}", hidden.len());
                    }
                    if needs_base && borrowed.is_none() {
                        if inner.analytic_key != base_want || inner.analytic_own {
                            let partitioned =
                                crate::scene::pipeline::wire_arena::partition_wires(&arena_wires, &draw_depths);
                            let (blocks, tracking) = inner.upload_block_wires_tracked(
                                device,
                                queue,
                                &partitioned.instanced,
                                &draw_depths,
                                &mut pipeline.block_geometry,
                            );
                            inner.gpu_block_wires = Arc::new(blocks);
                            let (circles, circle_slots) = inner.upload_circles_tracked(
                                device,
                                queue,
                                &partitioned.circle_instances,
                                &partitioned.circle_owners,
                            );
                            inner.gpu_circles = Arc::new(circles);
                            let (ellipses, ellipse_slots) = inner.upload_ellipses_tracked(
                                device,
                                queue,
                                &partitioned.ellipse_instances,
                                &partitioned.ellipse_owners,
                            );
                            inner.gpu_ellipses = Arc::new(ellipses);
                            inner.record_analytic_slots(tracking, circle_slots, ellipse_slots, vp.draw_depth_generation);
                            inner.partition_contributors.clone_from(&partitioned.contributors);
                            inner.partition_depth_generation = vp.draw_depth_generation;
                        }
                        // Built here or by this slot's arena build just now.
                        let taken = inner.take_analytic();
                        if taken.is_none() {
                            // No placements were recorded (several arenas, or
                            // split curve uploads), so there is nothing to copy:
                            // the slot now holds the base's uploads under its old
                            // key. Build this view's own set below instead, and
                            // stop every view from building the base again each
                            // frame, which also restarted the block levels of
                            // detail and so asked for the next frame.
                            pipeline.analytic_base_unshared = Some(base_want);
                            inner.analytic_key = u64::MAX;
                            inner.analytic_own = false;
                        }
                        pipeline.analytic_base = taken.map(|uploads| (base_want, uploads));
                    }
                    let copied = borrowed.or_else(|| {
                        pipeline
                            .analytic_base
                            .as_ref()
                            .and_then(|(_, uploads)| uploads.duplicate(device, queue))
                    });
                    if let Some(copy) = copied {
                        inner.install_analytic_copy(copy);
                        match inner.hide_analytic(queue, hidden) {
                            Ok(_) => {
                                inner.analytic_key = from_base;
                                inner.analytic_own = true;
                                pipeline.hidden_placements.retain(|_, copy| copy.upgrade().is_some());
                                pipeline
                                    .hidden_placements
                                    .insert(from_base, crate::scene::pipeline::HiddenPlacements::of(inner));
                            }
                            Err(reason) => {
                                inner.analytic_key = u64::MAX;
                                if crate::perf::enabled() {
                                    crate::perf_record!("[perf] analytic-from-base rebuild reason={reason}");
                                }
                            }
                        }
                    }
                }
                overlay_analytical = !own || inner.analytic_key == from_base;
                if inner.analytic_key != want && inner.analytic_key != from_base {
                    let source = if own { &vp_wires } else { &arena_wires };
                    let partitioned = crate::scene::pipeline::wire_arena::partition_wires(source, &draw_depths);
                    let blocks = inner.upload_block_wires(
                        device,
                        queue,
                        &partitioned.instanced,
                        &draw_depths,
                        &mut pipeline.block_geometry,
                    );
                    inner.gpu_block_wires = Arc::new(blocks);
                    let circles = inner.upload_circles_from_instances(device, queue, &partitioned.circle_instances);
                    inner.gpu_circles = Arc::new(circles);
                    let ellipses = inner.upload_ellipses_from_instances(device, queue, &partitioned.ellipse_instances);
                    inner.gpu_ellipses = Arc::new(ellipses);
                    inner.analytic_slots = None;
                    inner.partition_contributors.clone_from(&partitioned.contributors);
                    inner.partition_depth_generation = vp.draw_depth_generation;
                    inner.analytic_key = want;
                    inner.analytic_own = own;
                }
            }
            // The wires only this view shows over the shared base: a few
            // hundred, uploaded when they change and drawn unculled.
            match &base_wires {
                Some((base, _))
                    if inner.overlay_id != base.overlay_id || inner.overlay_analytical != overlay_analytical =>
                {
                    // The overlay carries its own blocks, circles and
                    // ellipses unless the view's own set already does.
                    let analytical = overlay_analytical;
                    let own_start = base.overlay_parts.last().map_or(0, |part| part.range.end);
                    let own = &base.overlay[own_start..];
                    let source = base.window_source.filter(|_| analytical).map(|id| (vp.instance_id, id));
                    inner.overlay_blocks.begin(source, &mut pipeline.previous_overlay);
                    inner.overlay_blocks.use_lod =
                        source.is_some() && vp.content_viewport && base.hidden.is_some();
                    inner.upload_overlay_wires(device, queue, own, &draw_depths, analytical);
                    inner.upload_overlay_text(device, queue, &base.overlay_text, own, &draw_depths);
                    // The parts another view of this frame (or an earlier one)
                    // drew alike are on the GPU already: draw their buffers.
                    // This view's last ones are held until then, or a lone
                    // viewport would upload again what it was just drawing.
                    let last = std::mem::take(&mut inner.overlay_shared);
                    let mut added = false;
                    for part in base.overlay_parts.iter() {
                        let key = part.key
                            ^ vp.draw_depth_generation.rotate_left(17)
                            ^ if analytical { 0xA4A1_0000_0000 } else { 0 };
                        let shared = match pipeline.shared_overlays.get(&key).and_then(std::sync::Weak::upgrade) {
                            Some(shared) => shared,
                            None => {
                                let shared = Arc::new(inner.upload_shared_overlay(
                                    device,
                                    queue,
                                    &base.overlay[part.range.clone()],
                                    &draw_depths,
                                    analytical,
                                ));
                                pipeline.shared_overlays.insert(key, Arc::downgrade(&shared));
                                added = true;
                                shared
                            }
                        };
                        inner.attach_shared_overlay(shared);
                    }
                    inner.overlay_blocks.finish(&mut pipeline.previous_overlay);
                    inner.overlay_id = base.overlay_id;
                    inner.overlay_analytical = analytical;
                    drop(last);
                    if added {
                        // Parts no slot draws any longer (`prune_shared_overlays`).
                        pipeline.shared_overlays.retain(|_, part| part.strong_count() > 0);
                    }
                }
                None if inner.overlay_id != 0 => {
                    pipeline.previous_overlay.forget(vp.instance_id);
                    inner.overlay_blocks = Default::default();
                    inner.upload_overlay_wires(device, queue, &[], &draw_depths, false);
                    inner.upload_overlay_text(device, queue, &TextSet::default(), &[], &draw_depths);
                    inner.overlay_shared.clear();
                    inner.overlay_id = 0;
                }
                _ => {}
            }
            // The preview replaces only the overlay line draw calls. Leave
            // the exact buffers, text, highlights and block reuse intact.
            let motion = base_wires.as_ref().and_then(|(base, _)| base.motion_preview.as_ref());
            if crate::perf::enabled() && motion.is_some() != inner.drawing_plan {
                crate::perf_record!("[perf] plan-preview active={}", motion.is_some());
            }
            inner.drawing_plan = motion.is_some();
            let keep = base_wires.as_ref().and_then(|(base, _)| base.keep_motion);
            if inner.plan_preview.as_ref().is_some_and(|(id, _)| Some(*id) != keep) {
                inner.plan_preview = None;
            }
            if let Some(plan) = motion {
                if inner.plan_preview.as_ref().is_none_or(|(id, _)| *id != plan.id) {
                    let preview = inner.upload_shared_overlay(device, queue, &plan.wires, &draw_depths, false);
                    inner.plan_preview = Some((plan.id, preview));
                }
            }
            let hidden = base_wires.as_ref().and_then(|(base, _)| base.hidden.as_deref());
            let hidden_sig = base_wires.as_ref().map_or(0, |(base, _)| base.hidden_sig);
            let cull_key = (
                arena_content ^ hidden_sig ^ base_lod_mark(inner, arena_owner),
                camera_view_key(vp),
                clip_size.width,
                clip_size.height,
            );
            let culls = if inner.wire_borrowed { arena_owner } else { Some(&*inner) }
                .filter(|source| source.wire_arena_id == arena_content);
            if let Some(source) = culls.filter(|_| inner.wire_cull_key != cull_key) {
                let t_cull = iced::time::Instant::now();
                let mut visible = if source.wire_arena_fallback_kind == Some(false) {
                    source.wire_arena_fallback.as_ref().clone()
                } else {
                    source
                        .wire_arena
                        .as_ref()
                        .map(|arena| {
                            arena.wire_gpus_visible_lod(
                                lod_step,
                                lod_now,
                                view_rot,
                                eye,
                                clip_size.width,
                                clip_size.height,
                                hidden,
                            )
                        })
                        .unwrap_or_default()
                };
                if source.wire_arena_fallback_kind == Some(true) {
                    visible.extend(source.wire_arena_fallback.iter().cloned());
                } else if let Some(arena) = source.wire_arena_mesh.as_ref() {
                    visible.extend(arena.wire_gpus_visible(
                        view_rot,
                        eye,
                        clip_size.width,
                        clip_size.height,
                        hidden,
                    ));
                }
                let cull_ms = t_cull.elapsed().as_secs_f64() * 1000.0;
                if crate::perf::enabled() {
                    crate::perf_record!(
                        "[perf] wire-cull {:>7.2}ms items={}",
                        cull_ms,
                        visible.len()
                    );
                }
                inner.gpu_wires = std::sync::Arc::new(visible);
                inner.wire_cull_key = cull_key;
                inner.wire_cull_view = Some(crate::scene::pipeline::wire_arena::WireCullView::new(
                    view_rot,
                    eye,
                    clip_size.width,
                    clip_size.height,
                ));
            }
            // Blocks uploaded again this frame have no level yet: the frame
            // is drawn as chosen now, and so is its signature.
            let (base_mark, base_chosen) = base_lod_choice(inner, arena_owner);
            let lod_mark_after = inner.choose_block_lod(lod_step, lod_now) ^ base_mark;
            inner.block_lod.set_base_chosen(base_chosen);
            if lod_mark_after != lod_mark {
                inner.render_sig = base_sig ^ lod_mark_after;
            }
            // The arena patched or built this frame, and blocks uploaded
            // again, ask with what they hold now.
            if let (Some(step), true) = (lod_step, vp.lod_resting) {
                if let Some(request) = lod_requests.iter_mut().rev().find(|request| request.0 == slots[i]) {
                    request.3 = lod_wires();
                } else {
                    lod_requests.push((slots[i], owner_slot, arena_content, lod_wires(), step));
                }
            } else if let Some(step) = lod_step.filter(|_| {
                vp.navigating && inner.overlay_blocks.use_lod && !Scene::low_memory_viewing()
            }) {
                // A zoom can outgrow the window's ready level before the
                // mouse wheel stops. Queue the current step for the blocks
                // already on the device. Leave the base wire gather for rest.
                lod_requests.push((slots[i], owner_slot, arena_content, None, step));
            }
            if vp.show_viewcube {
                inner.viewcube.upload(
                    queue,
                    vp.cam_rotation,
                    vp.compass_rotation,
                    vp.hover_region,
                    vp.viewcube_opacity,
                    self.viewcube_text_color,
                );
            }

            memory_stage("after-viewport");
            // A rejected allocation leaves buffers that are invalid but
            // indistinguishable from good ones at every cache key. Forget
            // them all, so the next frame rebuilds this slot instead of
            // drawing nothing for the rest of the session — which is what
            // sent a user to REGENALL to get the model back.
            if !headless && crate::scene::pipeline::gpu_errors_seen() != slot_errors_before {
                inner.forget_cached_keys();
            }
            if let Some(frame) = frame_memory {
                pipeline.pending_frame_memory.store(frame, std::sync::atomic::Ordering::Relaxed);
            }
            // A viewport that built what it draws has just queued its
            // uploads. Send them now: the GPU copies them while the next
            // viewport builds, and their staging memory is recycled instead of
            // a whole sheet's being held until the frame is submitted.
            if !headless && inner.cached_wire_id != wire_before {
                built_any = true;
                queue.submit([]);
                let _ = device.poll(iced::wgpu::PollType::Poll);
            }
        }
        pipeline.point_buffers.prune();
        // The workers that built those viewports go idle holding what they
        // freed; once the building stops, they give it back.
        if built_any {
            ocs_base::memory_trim::trim_soon();
        }
        if !headless {
            let prepare_ms = nav_prepare_started.elapsed().as_secs_f64() * 1000.0;
            crate::perf::note_prepare_time(prepare_ms);
            // The views this frame draws again; the others keep their frame.
            let drawn = || {
                slots
                    .iter()
                    .filter(|&&slot| !pipeline.inners[slot].skip_geometry)
                    .count()
            };
            if let Some(sample) = self.nav_perf {
                crate::perf::record(format_args!(
                    "[perf] nav-prepare op={} cause={} space={} mode={} input={:.2}ms build={:.2}ms prepare={:.2}ms elapsed={:.2}ms viewports={} drawn={}",
                    sample.op.label(),
                    sample.cause,
                    sample.space,
                    sample.mode,
                    sample.input_ms,
                    sample.build_ms,
                    prepare_ms,
                    sample.started.elapsed().as_secs_f64() * 1000.0,
                    self.viewports.len(),
                    drawn(),
                ));
            } else if crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] frame-prepare {:>7.2}ms viewports={} drawn={}",
                    prepare_ms,
                    self.viewports.len(),
                    drawn(),
                );
            }
            // Drop old levels, then process requests once every view of the
            // frame has drawn (a level drawn in it is in use).
            pipeline.shed_lod_levels(lod_now, crate::scene::pipeline::wire_lod::IDLE_MS, &slots);
            for (slot, owner, arena_content, wires, step) in lod_requests {
                request_lod_levels(
                    &pipeline.inners[slot],
                    owner.map(|owner| &pipeline.inners[owner]),
                    arena_content,
                    wires,
                    step,
                    &pipeline.wire_lod,
                    device,
                    queue,
                    lod_now,
                );
            }
            // Memory pressure shortens cold-slot retention without evicting siblings.
            let errors_now = crate::scene::pipeline::gpu_errors_seen();
            let urgent = recovering || errors_now != errors_at_entry;
            if matches!(self.viewports.as_slice(), [view] if view.model_tile) {
                pipeline.note_model_slot(slots[0]);
            } else {
                let mut content = self
                    .viewports
                    .iter()
                    .zip(&slots)
                    .filter_map(|(view, &slot)| view.content_viewport.then_some(slot));
                pipeline.note_layout_slot(match (content.next(), content.next()) {
                    (Some(slot), None) => Some(slot),
                    _ => None,
                });
            }
            let released = pipeline.release_idle_slots(device, &slots, urgent);
            if released > 0 && crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] slots-released n={released} urgent={urgent} slots={}",
                    pipeline.inners.len(),
                );
            }
            report_gpu_live(pipeline);
        }
    }

    fn render_inner(
        &self,
        pipeline: &MultiPipeline,
        encoder: &mut iced::wgpu::CommandEncoder,
        target: &iced::wgpu::TextureView,
        clip: &Rectangle<u32>,
        headless: bool,
    ) {
        if self.viewports.is_empty() {
            return;
        }
        let nav_render_started = iced::time::Instant::now();
        if !headless {
            pipeline
                .frame_rendered
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let clip_right = clip.x + clip.width;
        let clip_bottom = clip.y + clip.height;
        for vp in &self.viewports {
            let Some(slot) = pipeline.slot_by_instance.get(&vp.instance_id) else {
                continue;
            };
            let Some(inner) = pipeline.inners.get(*slot) else {
                continue;
            };
            let Some(placement) = inner.viewport else {
                continue;
            };
            let surface_dest = placement.surface;
            let left = surface_dest.x.max(clip.x);
            let top = surface_dest.y.max(clip.y);
            let surface_clip = Rectangle {
                x: left,
                y: top,
                width: (surface_dest.x + surface_dest.width)
                    .min(clip_right)
                    .saturating_sub(left),
                height: (surface_dest.y + surface_dest.height)
                    .min(clip_bottom)
                    .saturating_sub(top),
            };
            if surface_clip.width == 0 || surface_clip.height == 0 {
                continue;
            }
            // `mesh_fill` is false for Wireframe 2D / Wireframe 3D — flip
            // the draw path so meshes use the wireframe pipeline + the
            // pre-built triangle-edge index buffer.
            let mesh_wireframe = !vp.mesh_fill;
            inner.render(
                encoder,
                target,
                placement.raster,
                surface_dest,
                surface_clip,
                self.bg_color,
                mesh_wireframe,
                vp.hidden_line,
                vp.show_3d_edges,
            );
            // The ViewCube renders directly to the surface in the top-right corner
            // of the viewport. Skip it only when the top-right corner is off-canvas
            // or the visible area cannot fit the cube.
            if vp.show_viewcube
                && inner
                    .viewcube
                    .should_render(surface_dest, surface_clip, clip)
            {
                inner.viewcube.render(encoder, target, surface_clip);
            }
        }
        if !headless {
            if frame_memory_enabled() {
                use std::sync::atomic::Ordering::Relaxed;
                let frame = self.content_key();
                if pipeline.pending_frame_memory.compare_exchange(frame, 0, Relaxed, Relaxed).is_ok() {
                    // Attach to the encoder so the callback includes this
                    // frame's uploads and draw, without an extra submit or wait.
                    encoder.on_submitted_work_done(move || {
                        report_frame_memory(frame, None, "frame-complete", None);
                    });
                }
            }
            if let Some(delivery) = &self.layer_pick {
                if let Some((send, wires)) = delivery.lock().unwrap().take() {
                    let _ = send.send(wires);
                }
            }
            let render_ms = nav_render_started.elapsed().as_secs_f64() * 1000.0;
            crate::perf::note_frame_render(render_ms);
            if crate::perf::enabled() && render_ms >= 5.0 {
                for vp in &self.viewports {
                    let slot = pipeline.slot_by_instance.get(&vp.instance_id);
                    if let Some(inner) = slot.and_then(|slot| pipeline.inners.get(*slot)) {
                        crate::perf::record_frame_draws(render_ms, format_args!("{}", inner.draw_counts()));
                    }
                }
            }
            if let Some(sample) = self.nav_perf {
                crate::perf::record(format_args!(
                    "[perf] nav-render op={} space={} mode={} encode={:.2}ms elapsed={:.2}ms viewports={}",
                    sample.op.label(),
                    sample.space,
                    sample.mode,
                    render_ms,
                    sample.started.elapsed().as_secs_f64() * 1000.0,
                    self.viewports.len(),
                ));
            } else if crate::perf::enabled() && render_ms >= 5.0 {
                crate::perf_record!(
                    "[perf] frame-encode  {:>7.1}ms viewports={}",
                    render_ms,
                    self.viewports.len(),
                );
            }
        }
    }
}

impl Primitive {
    fn prepare_wire_highlights(
        &self,
        inner: &mut crate::scene::pipeline::Pipeline,
        device: &iced::wgpu::Device,
        queue: &iced::wgpu::Queue,
        vp: &ViewportData,
        wires: &[WireModel],
        draw_depths: &crate::scene::slot_table::DrawDepthMap,
        lent: Option<crate::scene::pipeline::LentArena<'_>>,
        arena_content: u64,
    ) {
        {
            use crate::scene::pipeline::point_gpu::HighlightSource;
            inner.points.prepare_highlights(
                device,
                queue,
                &vp.points,
                (draw_depths, vp.draw_depth_generation),
                HighlightSource {
                    handles: &vp.selected_handles,
                    except: None,
                    generation: [vp.selection_generation, 0],
                    color: self.selection_effect.then(|| opaque(self.selection_color)),
                },
                HighlightSource {
                    handles: &vp.hover_handles,
                    except: Some(&vp.selected_handles),
                    generation: [vp.selection_generation, vp.hover_generation],
                    color: Some(WireModel::hover()),
                },
            );
        }
        // Selection xray overlay — split into two independently cached
        // halves. The committed-selection half re-emits only when the
        // selection (or the wires under it) changed: a pick bumps
        // selection_generation and refreshes the overlay without
        // re-tessellating or re-uploading the main wire buffers. The
        // hover half re-emits on rollover / marquee ticks (hover_generation)
        // and on selection changes, because the hover overlay is
        // `hovered − selected`.
        let sel_key = (vp.wire_content_id, vp.selection_generation);
        let highlighted_geometry_unchanged = vp.selected_handles.is_empty()
            && vp.hover_handles.is_empty()
            || vp.wire_patch.as_ref().is_some_and(|(previous, patch)| {
                *previous == inner.cached_selection.0
                    && patch.changes.iter().all(|(handle, _)| {
                        !vp.selected_handles.contains(handle)
                            && !vp.hover_handles.contains(handle)
                    })
            });
        let selection_changed = inner.cached_selection.1 != vp.selection_generation;
        let hover_changed = inner.cached_hover_generation != Some(vp.hover_generation);
        let highlighted_geometry_changed =
            inner.cached_selection.0 != vp.wire_content_id && !highlighted_geometry_unchanged;
        let (selected_annotation_changed, annotation_context_changed) =
            annotation_sources_changed(inner, vp);
        let refresh_selected =
            selection_changed || highlighted_geometry_changed || selected_annotation_changed;
        let refresh_hover = hover_changed
            || selection_changed
            || highlighted_geometry_changed
            || annotation_context_changed;
        if refresh_selected || refresh_hover {
            // Keyed on what the arena holds (the shared base over one), so a
            // large selection tints it in place instead of re-emitting every
            // wire on the CPU (SELECT ALL: 130-260 ms).
            inner.prepare_highlight_wire_cache(arena_content, vp.draw_depth_generation);
            // The mask is drawn opaque: the highlight opacity is applied once,
            // in the composite (`upload_halo`). Drawn at the opacity, a thin
            // line's anti-aliased edge fell under the mask floor at low
            // settings and the halo broke into rings and stray dots (#4519).
            let sel_color = if self.selection_effect {
                Some(opaque(self.selection_color))
            } else {
                None
            };
            // Identity of the hover half's inputs for the text-upload
            // cache: generations + wire content + depth generation mix,
            // plus the hover-annotation source pointer (the Arc content
            // is immutable, so pointer equality is content equality).
            let hover_key = (
                vp.hover_generation
                    ^ vp.selection_generation.rotate_left(32)
                    ^ vp.wire_content_id.rotate_left(16)
                    ^ vp.draw_depth_generation.rotate_left(48),
                std::sync::Arc::as_ptr(&vp.annotation_context_wires) as usize as u64,
            );
            // `wires` is what the arena draws, its handle index's order. Over
            // a shared base the view's own wires (`ArenaBase::overlay`) are
            // highlighted as extra wires, as the annotation contexts are.
            let (selected_extra, hover_extra) = match vp.arena_base.as_ref().filter(|base| {
                !base.overlay.is_empty() && !Arc::ptr_eq(&base.overlay, &vp.annotation_context_wires)
            }) {
                Some(base) if !vp.selected_handles.is_empty() || !vp.hover_handles.is_empty() => {
                    let of = |wire: &WireModel| crate::scene::Scene::handle_from_wire_name(&wire.name);
                    let key = (
                        Arc::as_ptr(&base.overlay) as usize,
                        Arc::as_ptr(&vp.selected_annotation_context_wires) as usize,
                    );
                    let selected = match inner.cached_selected_extra.as_ref() {
                        Some((cached, set, selected))
                            if *cached == key
                                && (Arc::ptr_eq(set, &vp.selected_handles) || **set == *vp.selected_handles) =>
                        {
                            Arc::clone(selected)
                        }
                        _ => {
                            let mut selected: Vec<WireModel> = vp.selected_annotation_context_wires.as_ref().clone();
                            for wire in base.overlay.iter() {
                                // The extra lists sort wires by their own flag.
                                if of(wire).is_some_and(|handle| vp.selected_handles.contains(&handle)) {
                                    let mut wire = wire.clone();
                                    wire.selected = true;
                                    selected.push(wire);
                                }
                            }
                            let selected = Arc::new(selected);
                            inner.cached_selected_extra =
                                Some((key, Arc::clone(&vp.selected_handles), Arc::clone(&selected)));
                            selected
                        }
                    };
                    let mut hovered: Vec<WireModel> = vp.annotation_context_wires.as_ref().clone();
                    for wire in base.overlay.iter() {
                        match of(wire) {
                            Some(handle)
                                if !vp.selected_handles.contains(&handle) && vp.hover_handles.contains(&handle) =>
                            {
                                let mut wire = wire.clone();
                                wire.selected = false;
                                hovered.push(wire);
                            }
                            _ => {}
                        }
                    }
                    (Some(selected), Some(hovered))
                }
                _ => (None, None),
            };
            // A view freezing layers draws none of the base's objects it hides.
            let unhidden = |set: &Arc<rustc_hash::FxHashSet<document::Handle>>| {
                match vp.arena_base.as_ref().and_then(|base| base.hidden.as_ref()) {
                    Some(hidden) if set.iter().any(|handle| hidden.contains(handle)) => {
                        Arc::new(set.iter().filter(|handle| !hidden.contains(handle)).copied().collect())
                    }
                    _ => Arc::clone(set),
                }
            };
            let (selected_handles, hover_handles) = (unhidden(&vp.selected_handles), unhidden(&vp.hover_handles));
            inner.upload_split_highlights(
                device,
                queue,
                wires,
                &selected_handles,
                &hover_handles,
                selected_extra.as_ref().unwrap_or(&vp.selected_annotation_context_wires),
                hover_extra.as_deref().unwrap_or(&vp.annotation_context_wires),
                draw_depths,
                sel_color,
                vp.wire_content_id,
                vp.draw_depth_generation,
                refresh_selected,
                refresh_hover,
                hover_key,
                lent,
            );
            inner.cached_annotation_highlight_source =
                Some(Arc::clone(&vp.annotation_context_wires));
            inner.cached_selected_annotation_source =
                Some(Arc::clone(&vp.selected_annotation_context_wires));
        }
        // Advance the content id even when an unrelated entity patch kept
        // the existing overlay valid, so future deltas compare to the
        // arena generation actually on screen.
        inner.cached_selection = sel_key;
        inner.cached_hover_generation = Some(vp.hover_generation);
    }
}

/// The zoom step a view draws its wires at, `None` for the full detail: a
/// perspective view, a capture (headless), and a view whose wires are tested
/// against shaded or hidden faces, where a thinned chord could sink under the
/// surface it lies on. The faces of blocks come among the wires.
fn lod_step(
    vp: &ViewportData,
    clip: Size<u32>,
    headless: bool,
    faces_among_wires: impl FnOnce() -> bool,
) -> Option<i32> {
    let faces = (vp.mesh_fill || vp.hidden_line)
        && (!vp.meshes.is_empty() || !vp.face3d_wires.is_empty() || faces_among_wires());
    if headless || faces || !crate::scene::pipeline::wire_lod::enabled() {
        return None;
    }
    crate::scene::pipeline::wire_lod::view_step(vp.uniforms.view_rot, [clip.width, clip.height])
}

/// Ask `pool` for the levels of detail a view lacks at `step`, once
/// every view of frame `now` has drawn: its block arenas' and its base
/// arena's (`owner`'s when it draws that one's).
#[allow(clippy::too_many_arguments)]
fn request_lod_levels(
    inner: &crate::scene::pipeline::Pipeline,
    owner: Option<&crate::scene::pipeline::Pipeline>,
    arena_content: u64,
    wires: Option<Arc<Vec<WireModel>>>,
    step: i32,
    pool: &crate::scene::pipeline::wire_lod::LevelPool,
    device: &iced::wgpu::Device,
    queue: &iced::wgpu::Queue,
    now: crate::scene::pipeline::wire_lod::Now,
) {
    if let Some(layout) = inner.block_lod_layout() {
        inner.block_lod.request(pool, step, now, device, queue, layout);
    }
    let source = if inner.wire_borrowed { owner } else { Some(inner) };
    let arena = source
        .filter(|source| source.wire_arena_id == arena_content)
        .and_then(|source| source.wire_arena.as_ref());
    if let (Some(arena), Some(wires)) = (arena, wires) {
        arena.request_levels(step, &wires, pool, device, queue, now);
    }
}

/// Whether a slot still holds the frame of a view: the frame was drawn with
/// the same signature, and, once the view rests, at the same fraction of a
/// pixel. While the scene navigates, a frame a pan of the sheet slides by a
/// fraction of a pixel is moved by whole pixels instead of being drawn again;
/// the frame the view rests on draws it on its exact spot.
fn holds_frame(
    drawn_sig: u64,
    drawn_origin: [u32; 2],
    sig: u64,
    origin: [u32; 2],
    navigating: bool,
) -> bool {
    drawn_sig != u64::MAX && sig == drawn_sig && (navigating || origin == drawn_origin)
}

/// One slot's record of the frame it drew: whether that frame holds for a
/// frame with `sig` at `origin` (see [`holds_frame`]). The signature is
/// always recorded; the origin only of a frame drawn in full, so that a
/// frame kept while the view slides is drawn on its exact spot at rest.
fn settle_slot(
    render_sig: &mut u64,
    render_origin: &mut [u32; 2],
    sig: u64,
    origin: [u32; 2],
    navigating: bool,
) -> bool {
    let skip = holds_frame(*render_sig, *render_origin, sig, origin, navigating);
    *render_sig = sig;
    if !skip {
        *render_origin = origin;
    }
    skip
}

/// Whether the outlines drawn around the selected and the hovered objects
/// were built again since the slot uploaded them: `(selected, hovered)`.
fn annotation_sources_changed(
    inner: &crate::scene::pipeline::Pipeline,
    vp: &ViewportData,
) -> (bool, bool) {
    outlines_changed(
        [
            &inner.cached_selected_annotation_source,
            &inner.cached_annotation_highlight_source,
        ],
        [
            &vp.selected_annotation_context_wires,
            &vp.annotation_context_wires,
        ],
    )
}

/// [`annotation_sources_changed`] for the outlines a slot `uploaded` and
/// the ones a frame draws `now`: `(selected, hovered)`.
fn outlines_changed(
    uploaded: [&Option<Arc<Vec<WireModel>>>; 2],
    now: [&Arc<Vec<WireModel>>; 2],
) -> (bool, bool) {
    let changed = |uploaded: &Option<Arc<Vec<WireModel>>>, now: &Arc<Vec<WireModel>>| {
        uploaded.as_ref().map_or(!now.is_empty(), |uploaded| {
            !(uploaded.is_empty() && now.is_empty()) && !Arc::ptr_eq(uploaded, now)
        })
    };
    (changed(uploaded[0], now[0]), changed(uploaded[1], now[1]))
}

/// Hash of everything that determines one viewport's rendered scene image.
/// Two consecutive frames with the same signature are pixel-identical, so the
/// second may skip the geometry passes and re-blit the resolve texture (see the
/// scene-render cache in `Primitive::prepare` / `Pipeline::render`); at rest
/// the frame must also have been drawn at the same fraction of a pixel
/// ([`holds_frame`]). Navigating alone changes nothing in it.
///
/// Deliberately EXCLUDES `hover_region` — the ViewCube highlight renders in its
/// own always-on pass, so cube hover must not force a full scene re-render. Most
/// live previews remain in the signature; simple unclipped wires use a separate
/// surface overlay and do not dirty the cached resident scene.
fn render_signature(
    vp: &ViewportData,
    placement: &PhysicalViewport,
    direct_wire_preview: bool,
    hover_changes_base: bool,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    // Camera + per-view shading flags all live in the uniforms (view_rot, eye
    // high/low, viewport size, lineweight, flat_shade, transparency) — hashing
    // the raw POD bytes captures every pan / zoom / orbit / twist and toggle in
    // one shot. Identical camera state recomputes to identical bits, so a still
    // view never spuriously misses the cache.
    bytemuck::bytes_of(&vp.uniforms).hash(&mut h);
    vp.background_image
        .as_ref()
        .map(|image| std::sync::Arc::as_ptr(&image.pixels) as usize)
        .unwrap_or(0)
        .hash(&mut h);
    vp.environment_image
        .as_ref()
        .map(|image| std::sync::Arc::as_ptr(&image.pixels) as usize)
        .unwrap_or(0)
        .hash(&mut h);
    if vp.meshes.is_empty() {
        0usize
    } else {
        std::sync::Arc::as_ptr(&vp.meshes) as usize
    }
    .hash(&mut h);
    if vp.point_clouds.clouds.is_empty() {
        std::ptr::null()
    } else {
        std::sync::Arc::as_ptr(&vp.point_clouds)
    }
    .hash(&mut h);
    // The rasters drawn in the view. A zoom step has one drawn again with
    // no change of geometry (`Scene::apply_reseed`), so the epoch below
    // does not tell it: each raster is told by its pixel buffer.
    if let Some(map) = &vp.live_map {
        map.hash_into(&mut h);
    }
    vp.images.len().hash(&mut h);
    for image in vp.images.iter() {
        (std::sync::Arc::as_ptr(&image.pixels) as usize).hash(&mut h);
    }
    // The lights and the drawn share of the points (fewer while the scene
    // navigates) reach the point cloud pass alone: a view without point
    // clouds keeps its frame when navigation starts or stops.
    if !vp.point_clouds.clouds.is_empty() || !crate::scene::nav_keeps_frame() {
        vp.point_cloud_light.map(f32::to_bits).hash(&mut h);
        for plane in &vp.point_cloud_clip {
            plane.map(f64::to_bits).hash(&mut h);
        }
    }
    vp.frame_epoch.hash(&mut h);
    vp.selection_generation.hash(&mut h);
    vp.separate_wire_highlights.hash(&mut h);
    hover_changes_base.hash(&mut h);
    if hover_changes_base {
        vp.hover_generation.hash(&mut h);
    }
    vp.selected_sig.hash(&mut h);
    vp.wire_content_id.hash(&mut h);
    vp.points.content_gen().hash(&mut h);
    // Over the shared base the view draws the base and its overlay, not its
    // own set: a base or overlay recoloured anew (another plot style, or the
    // style cache rebuilt) draws the view again even when its own set, left
    // unstyled, is the same.
    vp.arena_base
        .as_ref()
        .map(|base| (base.content_id, base.overlay_id, base.motion_preview.as_ref().map(|plan| plan.id)))
        .hash(&mut h);
    vp.fill_mode.hash(&mut h);
    vp.view_wireframe.hash(&mut h);
    vp.show_2d_solid_fills.hash(&mut h);
    vp.draw_order_share.map(f32::to_bits).hash(&mut h);
    vp.mesh_fill.hash(&mut h);
    vp.show_3d_edges.hash(&mut h);
    vp.display_silhouette.hash(&mut h);
    vp.hidden_line.hash(&mut h);
    vp.occluded_edges.hash(&mut h);
    // ViewCube visibility is excluded from the *scene* signature elsewhere only
    // for the live-hover pass; here it MUST invalidate the cache so toggling the
    // cube (NAVVCUBE) re-renders and actually clears the last cube frame
    // instead of leaving its stale pixels on the cached surface.
    vp.show_viewcube.hash(&mut h);
    // Interaction-LOD hatch suppression: differs the signature so the settle
    // frame (skip_hatch flips false) re-renders with hatches and re-caches.
    vp.skip_hatch.hash(&mut h);
    vp.skip_background.hash(&mut h);
    vp.points_alone.hash(&mut h);
    placement.size.width.hash(&mut h);
    placement.size.height.hash(&mut h);
    // The fraction of a pixel the frame is placed at is not part of it:
    // `holds_frame` compares it once the view rests. Panning a sheet moves
    // each viewport's frame by a fraction of a pixel as well; while the view
    // moves, that fraction alone does not draw the viewports again, and the
    // frame the view rests on draws them on their exact spot.
    if !crate::scene::nav_keeps_frame() {
        vp.navigating.hash(&mut h);
    }
    placement.raster.width.to_bits().hash(&mut h);
    placement.raster.height.to_bits().hash(&mut h);
    // Live overlay (command preview / interim / grip drag). Small — a handful
    // of wires — so hashing its coordinates is cheap and catches the endpoint
    // moving with the cursor as well as the preview appearing / clearing.
    if !direct_wire_preview && !vp.preview_wires.is_empty() {
        hash_preview_wires(&vp.preview_wires, &mut h);
    }
    // Live hatch preview. Pattern-origin grip drags keep the boundary fixed and
    // move only the family anchors, so hash both geometry and pattern data.
    vp.preview_hatches.len().hash(&mut h);
    for model in vp.preview_hatches.iter() {
        model.world_origin[0].to_bits().hash(&mut h);
        model.world_origin[1].to_bits().hash(&mut h);
        model.boundary.len().hash(&mut h);
        for point in model.boundary.iter() {
            point[0].to_bits().hash(&mut h);
            point[1].to_bits().hash(&mut h);
        }
        for component in model.color {
            component.to_bits().hash(&mut h);
        }
        model.angle_offset.to_bits().hash(&mut h);
        model.scale.to_bits().hash(&mut h);
        match &model.pattern {
            crate::scene::model::hatch_model::HatchPattern::Solid => {
                0_u8.hash(&mut h);
            }
            crate::scene::model::hatch_model::HatchPattern::Pattern(families) => {
                1_u8.hash(&mut h);
                families.len().hash(&mut h);
                for family in families {
                    family.angle_deg.to_bits().hash(&mut h);
                    family.x0.to_bits().hash(&mut h);
                    family.y0.to_bits().hash(&mut h);
                    family.dx.to_bits().hash(&mut h);
                    family.dy.to_bits().hash(&mut h);
                    for dash in &family.dashes {
                        dash.to_bits().hash(&mut h);
                    }
                }
            }
            crate::scene::model::hatch_model::HatchPattern::Gradient {
                angle_deg,
                color2,
                kind,
                invert,
                shift,
                ..
            } => {
                2_u8.hash(&mut h);
                angle_deg.to_bits().hash(&mut h);
                for component in color2 {
                    component.to_bits().hash(&mut h);
                }
                kind.shader_kind().hash(&mut h);
                invert.hash(&mut h);
                shift.to_bits().hash(&mut h);
            }
        }
    }
    // Grip-drag / command-preview glyph quads (issue #316). A pure-text slide
    // leaves `preview_wires` empty and moves ONLY these, so a signature that
    // ignored them would let the scene-render cache freeze the dragged text at
    // its first frame (re-blitting a stale texture) until release. Small — one
    // dragged entity — so hashing every vertex is cheap. Hash the high AND low
    // halves of the double-single position: a sub-unit slide at UTM scale shifts
    // only the low residual, so hashing the high f32 alone would miss it.
    // Drawn by the direct overlay pass: not part of the cached base scene.
    if !direct_wire_preview {
        vp.preview_text_verts.len().hash(&mut h);
        for v in vp.preview_text_verts.iter() {
            v.pos[0].to_bits().hash(&mut h);
            v.pos[1].to_bits().hash(&mut h);
            v.pos_low[0].to_bits().hash(&mut h);
            v.pos_low[1].to_bits().hash(&mut h);
        }
    }
    h.finish()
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

/// What a shared overlay part draws (`Scene::overlay_order`): what
/// [`hash_preview_wires`] tells apart, and what the overlay pass reads besides.
fn hash_overlay_part(wires: &[WireModel], h: &mut impl std::hash::Hasher) {
    use crate::par::prelude::*;
    use std::hash::{Hash, Hasher};
    // Each wire on its own, on all cores: the walks along a large site hold
    // hundreds of megabytes.
    let of_wire = |wire: &WireModel| {
        let mut h = rustc_hash::FxHasher::default();
        hash_preview_wires(std::slice::from_ref(wire), &mut h);
        wire.aci.hash(&mut h);
        wire.aabb.map(f32::to_bits).hash(&mut h);
        wire.selected.hash(&mut h);
        wire.snap_only.hash(&mut h);
        wire.plot_visible.hash(&mut h);
        wire.effective_layer().hash(&mut h);
        wire.block_member().hash(&mut h);
        wire.follows_scale().hash(&mut h);
        h.finish()
    };
    wires.par_iter().map(of_wire).collect::<Vec<u64>>().hash(h);
}

/// The overlay Vec is rebuilt by build_primitive even on unrelated UI events.
/// Hash rendered content, never its allocation address. Include low residuals
/// (UTM-scale motion), style and analytical curves as well as high coordinates.
fn hash_preview_wires(wires: &[WireModel], h: &mut impl std::hash::Hasher) {
    use crate::scene::model::wire_model::TangentGeom;
    use std::hash::Hash;
    wires.len().hash(h);
    for w in wires {
        w.name.hash(h);
        w.points_low.hash_into(h);
        for data in [w.points.as_slice(), w.fill_tris.as_slice(), w.fill_tris_low.as_slice()] {
            bytemuck::cast_slice::<_, u8>(data).hash(h);
        }
        let pat = w.pattern();
        for data in [
            &w.taper_widths[..],
            &w.pattern_stations,
            &w.color,
            &pat,
        ] {
            bytemuck::cast_slice::<_, u8>(data).hash(h);
        }
        for value in [w.pattern_length(), w.line_weight_px, w.world_width] {
            value.to_bits().hash(h);
        }
        w.depth_override().map(f32::to_bits).hash(h);
        w.dash_closure.hash(h);
        w.plinegen.hash(h);
        w.dash_from_start.hash(h);
        w.display_visible.hash(h);
        w.fill_is_3d.hash(h);
        w.fill_is_2d_solid.hash(h);
        w.solid_normal.map(|normal| normal.map(f32::to_bits)).hash(h);
        bytemuck::cast_slice::<_, u8>(&w.text_verts).hash(h);
        w.text_halo().hash(h);
        w.point_marker.is_some().hash(h);
        if let Some(marker) = w.point_marker.as_deref().copied() {
            for v in [marker.origin, marker.normal, marker.axis_x, marker.axis_y] {
                v.to_array().map(f64::to_bits).hash(h);
            }
            marker.viewport_percent.to_bits().hash(h);
        }
        w.tangent_from_points.hash(h);
        w.tangent_geoms.len().hash(h);
        for geometry in &w.tangent_geoms {
            std::mem::discriminant(geometry).hash(h);
            match geometry {
                TangentGeom::Line { p1, p2 } => {
                    p1.map(f32::to_bits).hash(h);
                    p2.map(f32::to_bits).hash(h);
                }
                TangentGeom::Circle { center, radius } => {
                    center.map(f32::to_bits).hash(h);
                    radius.to_bits().hash(h);
                }
                TangentGeom::PlanarCircle {
                    center,
                    axis_x,
                    axis_y,
                    radius,
                } => {
                    for v in [center, axis_x, axis_y] {
                        v.map(f64::to_bits).hash(h);
                    }
                    radius.to_bits().hash(h);
                }
                TangentGeom::Arc {
                    center,
                    axis_x,
                    axis_y,
                    radius,
                    start_angle,
                    end_angle,
                } => {
                    for v in [center, axis_x, axis_y] {
                        v.map(f64::to_bits).hash(h);
                    }
                    for v in [radius, start_angle, end_angle] {
                        v.to_bits().hash(h);
                    }
                }
                TangentGeom::PlanarEllipse {
                    center,
                    major_axis,
                    normal,
                    minor_axis_ratio,
                    start_param,
                    end_param,
                } => {
                    for v in [center, major_axis, normal] {
                        v.map(f64::to_bits).hash(h);
                    }
                    for v in [minor_axis_ratio, start_param, end_param] {
                        v.to_bits().hash(h);
                    }
                }
            }
        }
        w.render_instance.is_some().hash(h);
        if let Some(instance) = w.render_instance.as_deref().copied() {
            instance.source_id.hash(h);
            instance.translation.map(f64::to_bits).hash(h);
        }
        w.stub().is_some().hash(h);
        if let Some(stub) = w.stub() {
            Arc::as_ptr(&stub.prototype).hash(h);
            stub.delta.map(f64::to_bits).hash(h);
            stub.depth_delta.to_bits().hash(h);
            stub.linear.map(|rows| rows.map(|row| row.map(f64::to_bits))).hash(h);
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::scene) struct PhysicalViewport {
    size: Size<u32>,
    raster: Rectangle,
    surface: Rectangle<u32>,
    uv_offset: [f32; 2],
    uv_scale: [f32; 2],
}

impl PhysicalViewport {
    /// The target pixel the viewport's own textures start at.
    pub(in crate::scene) fn surface_origin(&self) -> [u32; 2] {
        [self.surface.x, self.surface.y]
    }

    /// The fraction of a pixel the frame is drawn at, as bits.
    fn origin_bits(&self) -> [u32; 2] {
        [self.raster.x.to_bits(), self.raster.y.to_bits()]
    }

    /// The visible surface rectangle maps 1:1 onto the offscreen raster: the
    /// viewport lies fully inside the window and on whole pixels.
    fn surface_matches_raster(&self) -> bool {
        self.uv_scale == [1.0, 1.0]
            && self.raster.x == 0.0
            && self.raster.y == 0.0
            && self.raster.width == self.size.width as f32
            && self.raster.height == self.size.height as f32
    }
}

fn physical_viewport(rect: Rectangle, window: Size<u32>) -> PhysicalViewport {
    let x = rect.x.floor();
    let y = rect.y.floor();
    let right = (rect.x + rect.width).ceil();
    let bottom = (rect.y + rect.height).ceil();
    let width = (right - x).max(1.0);
    let height = (bottom - y).max(1.0);
    let left = x.clamp(0.0, window.width as f32);
    let top = y.clamp(0.0, window.height as f32);
    let visible_w = (right.min(window.width as f32) - left).max(0.0);
    let visible_h = (bottom.min(window.height as f32) - top).max(0.0);
    PhysicalViewport {
        size: Size::new(width as u32, height as u32),
        raster: Rectangle {
            x: rect.x - x,
            y: rect.y - y,
            width: rect.width.max(0.0),
            height: rect.height.max(0.0),
        },
        surface: Rectangle {
            x: left as u32,
            y: top as u32,
            width: visible_w as u32,
            height: visible_h as u32,
        },
        uv_offset: [(left - x) / width, (top - y) / height],
        uv_scale: [visible_w / width, visible_h / height],
    }
}

#[cfg(any(test, feature = "test-hooks"))]
impl Primitive {
    /// The signature `prepare` takes of each viewport's frame when the
    /// canvas is `bounds` in a window of its own size at scale 1, with no
    /// preview drawn over the scene and nothing hovered.
    #[cfg(test)]
    pub(in crate::scene) fn frame_signatures(&self, bounds: Rectangle) -> Vec<u64> {
        let window = Size::new(bounds.width.ceil() as u32, bounds.height.ceil() as u32);
        self.viewports
            .iter()
            .map(|vp| {
                let placement = physical_viewport(
                    Rectangle {
                        x: bounds.x + vp.screen_rect.x * bounds.width,
                        y: bounds.y + vp.screen_rect.y * bounds.height,
                        width: vp.screen_rect.width * bounds.width,
                        height: vp.screen_rect.height * bounds.height,
                    },
                    window,
                );
                render_signature(vp, &placement, false, !vp.separate_wire_highlights)
            })
            .collect()
    }

    /// Whether the scene navigates, as each viewport is told.
    #[cfg(test)]
    pub(in crate::scene) fn frame_navigating(&self) -> Vec<bool> {
        self.viewports.iter().map(|vp| vp.navigating).collect()
    }

    /// The fraction of a pixel each viewport's frame is drawn at, for the
    /// same canvas as [`Self::frame_signatures`].
    #[cfg(test)]
    pub(in crate::scene) fn frame_origins(&self, bounds: Rectangle) -> Vec<[u32; 2]> {
        let window = Size::new(bounds.width.ceil() as u32, bounds.height.ceil() as u32);
        self.viewports
            .iter()
            .map(|vp| {
                physical_viewport(
                    Rectangle {
                        x: bounds.x + vp.screen_rect.x * bounds.width,
                        y: bounds.y + vp.screen_rect.y * bounds.height,
                        width: vp.screen_rect.width * bounds.width,
                        height: vp.screen_rect.height * bounds.height,
                    },
                    window,
                )
                .origin_bits()
            })
            .collect()
    }
}

#[cfg(test)]
mod preview_signature_tests {
    use super::*;
    use std::hash::Hasher;

    fn signature(wires: &[WireModel]) -> u64 {
        let mut h = rustc_hash::FxHasher::default();
        hash_preview_wires(wires, &mut h);
        h.finish()
    }

    #[test]
    fn preview_signature_tracks_content_instead_of_allocations() {
        let wires = Arc::new(vec![WireModel::solid_f64(
            "rubber_band".into(),
            vec![[6_000_000.0, 0.0, 0.0], [6_000_010.0, 1.0, 0.0]],
            WireModel::CYAN,
            false,
        )]);
        let mut rebuilt = Arc::new(wires.as_ref().clone());
        assert!(!Arc::ptr_eq(&wires, &rebuilt));
        assert_eq!(signature(&wires), signature(&rebuilt));
        // Sub-f32 motion must still invalidate at large world coordinates.
        Arc::make_mut(&mut rebuilt)[0].points_low.dense_mut()[1][0] += 0.001;
        assert_ne!(signature(&wires), signature(&rebuilt));
        let mut style = wires.as_ref().clone();
        style[0].color = WireModel::WHITE;
        assert_ne!(signature(&wires), signature(&style));
        assert_ne!(signature(&wires), signature(&[]));
    }
}

#[cfg(test)]
mod pixel_placement_tests {
    use super::*;

    #[test]
    fn raster_and_blit_preserve_fractional_position_at_different_scales() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for x in [-17.37, 0.25, 13.61, 199.7] {
                for width in [0.4, 18.73, 181.83] {
                    let rect = Rectangle {
                        x: x * scale,
                        y: 12.13 * scale,
                        width: width * scale,
                        height: 91.17 * scale,
                    };
                    let placement = physical_viewport(rect, Size::new(256, 256));
                    assert!(placement.raster.x >= 0.0 && placement.raster.x < 1.0);
                    assert!(
                        placement.raster.x + placement.raster.width
                            <= placement.size.width as f32 + 1e-5
                    );
                    if placement.surface.width == 0 {
                        continue;
                    }
                    // Follow a model point through rasterization, texture UV
                    // crop, then the blit; paper geometry lands directly here.
                    for u in [0.0, 0.1, 0.5, 0.9, 1.0] {
                        let texture_x = placement.raster.x + u * placement.raster.width;
                        let output_x = placement.surface.x as f32
                            + (texture_x / placement.size.width as f32 - placement.uv_offset[0])
                                / placement.uv_scale[0]
                                * placement.surface.width as f32;
                        assert!((output_x - (rect.x + u * rect.width)).abs() < 0.0001);
                    }
                    assert!(
                        (placement.uv_scale[0] * placement.size.width as f32
                            - placement.surface.width as f32)
                            .abs()
                            < 1e-5
                    );
                }
            }
        }
    }

    #[test]
    fn integer_translation_reuses_the_same_raster_placement() {
        let rect = Rectangle {
            x: 13.25,
            y: 27.5,
            width: 100.75,
            height: 51.25,
        };
        let first = physical_viewport(rect, Size::new(512, 512));
        let moved = physical_viewport(
            Rectangle {
                x: rect.x + 20.0,
                ..rect
            },
            Size::new(512, 512),
        );
        assert_eq!(first.raster, moved.raster);
        assert_eq!(first.size, moved.size);
        assert_eq!(first.uv_scale, moved.uv_scale);
        assert_eq!(moved.surface.x, first.surface.x + 20);
    }

    #[test]
    fn viewcube_visibility_across_display_scales_and_bounds() {
        use crate::scene::pipeline::viewcube::viewcube_should_render;

        // Model space viewports across standard UI display scales and fractional layouts
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let window = Size::new((1920.0 * scale) as u32, (1080.0 * scale) as u32);
            let bounds = Rectangle {
                x: 0.0,
                y: 154.5,
                width: 1920.0,
                height: 800.3,
            };
            let rect = Rectangle {
                x: bounds.x * scale,
                y: bounds.y * scale,
                width: bounds.width * scale,
                height: bounds.height * scale,
            };
            let placement = physical_viewport(rect, window);
            let clip = Rectangle {
                x: (bounds.x * scale).round() as u32,
                y: (bounds.y * scale).round() as u32,
                width: (bounds.width * scale).round() as u32,
                height: (bounds.height * scale).round() as u32,
            };
            let clip_right = clip.x + clip.width;
            let clip_bottom = clip.y + clip.height;
            let left = placement.surface.x.max(clip.x);
            let top = placement.surface.y.max(clip.y);
            let surface_clip = Rectangle {
                x: left,
                y: top,
                width: (placement.surface.x + placement.surface.width)
                    .min(clip_right)
                    .saturating_sub(left),
                height: (placement.surface.y + placement.surface.height)
                    .min(clip_bottom)
                    .saturating_sub(top),
            };
            let viewcube_side = (crate::scene::VIEWCUBE_RENDER_PX.ceil() * scale).ceil() as u32;
            assert!(
                viewcube_should_render(placement.surface, surface_clip, &clip, viewcube_side),
                "ViewCube must be visible in model space at scale {scale}"
            );
        }

        // Paper space viewport scrolled off the top edge: should not render
        let clip: Rectangle<u32> = Rectangle {
            x: 0,
            y: 100,
            width: 1000,
            height: 800,
        };
        let scrolled_off_top: Rectangle<u32> = Rectangle {
            x: 50,
            y: 50,
            width: 400,
            height: 300,
        }; // y is above clip.y (100)
        let left = scrolled_off_top.x.max(clip.x);
        let top = scrolled_off_top.y.max(clip.y);
        let surface_clip = Rectangle {
            x: left,
            y: top,
            width: (scrolled_off_top.x + scrolled_off_top.width)
                .min(clip.x + clip.width)
                .saturating_sub(left),
            height: (scrolled_off_top.y + scrolled_off_top.height)
                .min(clip.y + clip.height)
                .saturating_sub(top),
        };
        assert!(
            !viewcube_should_render(scrolled_off_top, surface_clip, &clip, 120),
            "ViewCube must hide when top-right corner is off top of canvas"
        );

        // Paper space viewport scrolled off the right edge: should not render
        let scrolled_off_right: Rectangle<u32> = Rectangle {
            x: 800,
            y: 150,
            width: 400,
            height: 300,
        }; // x + w (1200) exceeds clip right (1000)
        let left = scrolled_off_right.x.max(clip.x);
        let top = scrolled_off_right.y.max(clip.y);
        let surface_clip = Rectangle {
            x: left,
            y: top,
            width: (scrolled_off_right.x + scrolled_off_right.width)
                .min(clip.x + clip.width)
                .saturating_sub(left),
            height: (scrolled_off_right.y + scrolled_off_right.height)
                .min(clip.y + clip.height)
                .saturating_sub(top),
        };
        assert!(
            !viewcube_should_render(scrolled_off_right, surface_clip, &clip, 120),
            "ViewCube must hide when top-right corner is off right of canvas"
        );
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn fractional_viewports_keep_wire_pixels_aligned_after_blitting() {
        use iced::futures::executor::block_on;
        use iced::wgpu;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("GPU adapter");
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .expect("GPU device");
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut pipeline =
            crate::scene::pipeline::Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8Unorm);
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pixel placement regression"),
            size: wgpu::Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pixel readback"),
            size: 256 * 256 * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        for (x, width, parent_clip) in [
            (13.37, 181.83, false),
            (-12.61, 187.29, false),
            (19.75, 173.75, false),
            (13.37, 181.83, true),
            (-12.61, 187.29, true),
            (19.75, 173.75, true),
        ] {
            let rect = Rectangle {
                x,
                y: 18.37,
                width,
                height: 181.83,
            };
            let placement = physical_viewport(rect, Size::new(256, 256));
            pipeline.ensure_depth_texture(&device, placement.size);
            pipeline.upload_blit_uv(&queue, placement.uv_offset, placement.uv_scale);
            let mut uniforms = Uniforms::new(
                &Camera::default(),
                Rectangle::with_size(Size::new(width, rect.height)),
                false,
            );
            uniforms.eye_high = [0.0; 3];
            uniforms.eye_low = [0.0; 3];
            uniforms.view_rot = Mat4::IDENTITY;
            pipeline.upload_uniforms(&device, &queue, &uniforms);
            let u = 0.73;
            let ndc_x = 2.0 * u - 1.0;
            let wire = WireModel::solid(
                "alignment".into(),
                vec![[ndc_x, -0.8, 0.5], [ndc_x, 0.8, 0.5]],
                [1.0; 4],
                false,
            );
            pipeline.upload_preview_wires(&device, &queue, &[wire], &Default::default());
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            let clip = if parent_clip {
                Rectangle {
                    x: placement.surface.x + 11,
                    y: 64,
                    width: placement.surface.width - 22,
                    height: 96,
                }
            } else {
                placement.surface
            };
            pipeline.render(
                &mut encoder,
                &view,
                placement.raster,
                placement.surface,
                clip,
                [0.0, 0.0, 0.0, 1.0],
                false,
                false,
                false,
            );
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &target,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256 * 4),
                        rows_per_image: Some(256),
                    },
                },
                wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit([encoder.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    tx.send(result).unwrap();
                });
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            rx.recv().unwrap().unwrap();
            {
                let bytes = readback.slice(..).get_mapped_range();
                let row = (rect.y + rect.height * 0.5) as usize;
                let expected = rect.x + u * rect.width;
                let row_has_wire = bytes[48 * 256 * 4..49 * 256 * 4]
                    .chunks_exact(4)
                    .any(|pixel| pixel[..3] != [0, 0, 0]);
                assert_eq!(
                    row_has_wire, !parent_clip,
                    "parent clip must exclude the wire at row 48"
                );
                let mut weight = 0.0;
                let mut center = 0.0;
                for column in (expected as usize - 4)..=(expected as usize + 4) {
                    let value = bytes[(row * 256 + column) * 4] as f32;
                    weight += value;
                    center += (column as f32 + 0.5) * value;
                }
                assert!(weight > 0.0, "wire must produce pixels");
                assert!(
                    (center / weight - expected).abs() < 0.25,
                    "x={x}, width={width}, expected={expected}, actual={}",
                    center / weight
                );
            }
            readback.unmap();
        }
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// Apply a clip-space crop to `view_proj` so the sub-rect of the original
/// view defined by UV offset `(uo, vo)` + scale `(us, vs)` is remapped to
/// NDC `[-1, 1]^2`. Identity transform when the sub-rect is the whole
/// view (`uo=vo=0`, `us=vs=1`). Used by viewports that hang off the
/// canvas — the camera frustum stays at full-vp aspect, but only the
/// visible portion lands in the MSAA target.
fn crop_view_proj(view_proj: glam::Mat4, uo: f32, vo: f32, us: f32, vs: f32) -> glam::Mat4 {
    // Build the matrix that maps the visible clip-space sub-rect
    //   x ∈ [2uo - 1, 2(uo+us) - 1]
    //   y ∈ [1 - 2(vo+vs), 1 - 2vo]
    // back to NDC [-1, 1]^2. (Texture v is top-down → camera y flips.)
    let us = us.max(1e-6);
    let vs = vs.max(1e-6);
    let sx = 1.0 / us;
    let sy = 1.0 / vs;
    let tx = (1.0 - 2.0 * uo - us) / us;
    let ty = -(1.0 - 2.0 * vo - vs) / vs;
    let crop = glam::Mat4::from_cols_array(&[
        sx, 0.0, 0.0, 0.0, // col 0
        0.0, sy, 0.0, 0.0, // col 1
        0.0, 0.0, 1.0, 0.0, // col 2
        tx, ty, 0.0, 1.0, // col 3
    ]);
    crop * view_proj
}

fn normalized_direction(value: [f64; 3], fallback: [f32; 3]) -> [f32; 3] {
    let length = (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt();
    if length <= 1e-12 {
        fallback
    } else {
        [
            (value[0] / length) as f32,
            (value[1] / length) as f32,
            (value[2] / length) as f32,
        ]
    }
}

fn solar_direction(
    sun: &document::objects::Sun,
    geo: &document::objects::GeoData,
) -> Option<[f32; 3]> {
    if sun.julian_day < 1_000_000 {
        return None;
    }
    let daylight_ms = if sun.is_daylight_savings_on {
        3_600_000.0
    } else {
        0.0
    };
    let jd = sun.julian_day as f64 + (sun.milliseconds as f64 - daylight_ms) / 86_400_000.0;
    let days = jd - 2_451_545.0;
    let mean_longitude = (280.460 + 0.985_647_4 * days).to_radians();
    let mean_anomaly = (357.528 + 0.985_600_3 * days).to_radians();
    let ecliptic_longitude = mean_longitude
        + (1.915 * mean_anomaly.sin() + 0.020 * (2.0 * mean_anomaly).sin()).to_radians();
    let obliquity = (23.439 - 0.000_000_4 * days).to_radians();
    let right_ascension =
        (obliquity.cos() * ecliptic_longitude.sin()).atan2(ecliptic_longitude.cos());
    let declination = (obliquity.sin() * ecliptic_longitude.sin()).asin();
    let local_sidereal =
        (280.460_618_37 + 360.985_647_366_29 * days + geo.reference_point.x).to_radians();
    let hour_angle = (local_sidereal - right_ascension + std::f64::consts::PI)
        .rem_euclid(std::f64::consts::TAU)
        - std::f64::consts::PI;
    let latitude = geo.reference_point.y.to_radians();
    let east_component = -declination.cos() * hour_angle.sin();
    let north_component =
        declination.sin() * latitude.cos() - declination.cos() * hour_angle.cos() * latitude.sin();
    let up_component =
        declination.sin() * latitude.sin() + declination.cos() * hour_angle.cos() * latitude.cos();
    if up_component <= 0.0 {
        return None;
    }
    let north = normalized_direction(
        [geo.north_direction.x, geo.north_direction.y, 0.0],
        [0.0, 1.0, 0.0],
    );
    let east = [north[1], -north[0], 0.0];
    let up = normalized_direction(
        [geo.up_direction.x, geo.up_direction.y, geo.up_direction.z],
        [0.0, 0.0, 1.0],
    );
    Some(normalized_direction(
        [
            -(east[0] as f64 * east_component
                + north[0] as f64 * north_component
                + up[0] as f64 * up_component),
            -(east[1] as f64 * east_component
                + north[1] as f64 * north_component
                + up[1] as f64 * up_component),
            -(east[2] as f64 * east_component
                + north[2] as f64 * north_component
                + up[2] as f64 * up_component),
        ],
        [0.0, 0.0, -1.0],
    ))
}

// ── Render-style helpers (impl Scene) ────────────────────────────────────

/// Report what the renderer is holding on the device, when it changes.
///
/// Only on change: `prepare` runs thousands of times a session and these
/// numbers move a handful of times. RSS is deliberately not used — the
/// allocator and the driver both retain high-water memory that RSS cannot tell
/// apart from live resources.
#[cfg(all(test, feature = "performance-audit"))]
pub fn performance_audit_report_gpu_live(pipeline: &crate::scene::pipeline::MultiPipeline) {
    report_gpu_live(pipeline);
}

/// Separate the three biggest cold-copy batches on DX12 and Vulkan. Keep the
/// normal one-submit path for small views and other backends.
fn split_cold_upload_enabled(device: &iced::wgpu::Device) -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("OCS_DX12_SPLIT_UPLOAD").as_deref() != Some("0".as_ref()))
        && splits_cold_uploads(device.adapter_info().backend)
}

/// The backends whose cold uploads go in several submissions.
///
/// Each submission lets wgpu take back the staging of the copies before it.
/// In one, the staging of every viewport a sheet uploads is alive at once.
/// Vulkan allocates staging where the CPU can write, and with a resizable
/// BAR that is video memory: a sheet of 23 viewports held 2.4 GB more of it
/// and ran an 8 GB card out of memory; every frame after that failed.
fn splits_cold_uploads(backend: iced::wgpu::Backend) -> bool {
    matches!(backend, iced::wgpu::Backend::Dx12 | iced::wgpu::Backend::Vulkan)
}

#[cfg(test)]
mod cold_upload_split_tests {
    use super::*;
    use iced::wgpu::Backend;

    #[test]
    fn a_vulkan_cold_upload_goes_in_several_submissions() {
        // In one submission, every staging copy of a sheet's viewports was
        // alive at once. On Vulkan that staging can sit in video memory, and
        // a sheet of 23 viewports ran an 8 GB card out of it.
        assert!(splits_cold_uploads(Backend::Vulkan));
        assert!(splits_cold_uploads(Backend::Dx12));
    }

    #[test]
    fn the_other_backends_keep_one_submission() {
        for backend in [Backend::Metal, Backend::Gl, Backend::BrowserWebGpu, Backend::Noop] {
            assert!(!splits_cold_uploads(backend), "{backend:?}");
        }
    }
}

fn frame_memory_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::perf::enabled() && *ENABLED.get_or_init(|| {
        !cfg!(target_arch = "wasm32") && std::env::var_os("PERF_FRAME_MEMORY").is_some()
    })
}

fn report_frame_memory(
    frame: u64,
    viewport: Option<usize>,
    stage: &str,
    device: Option<&iced::wgpu::Device>,
) {
    let (rss, commit) = ocs_base::sysinfo::process_memory_bytes();
    // The allocator report excludes resources not managed by wgpu's backend
    // allocator. Collect it outside the submission callback.
    let allocator = device.and_then(iced::wgpu::Device::generate_allocator_report);
    let gpu = allocator.as_ref().map(|report| serde_json::json!({
        "allocated_bytes": report.total_allocated_bytes,
        "reserved_bytes": report.total_reserved_bytes,
        "allocations": report.allocations.len(),
        "blocks": report.blocks.len(),
        "labeled_staging_bytes": report.allocations.iter()
            .filter(|allocation| allocation.name == "(wgpu internal) Staging")
            .map(|allocation| allocation.size).sum::<u64>(),
    }));
    crate::perf_record!("[perf] frame-memory-json {}", serde_json::json!({
        "frame": frame,
        "viewport": viewport,
        "stage": stage,
        "process_rss_bytes": rss,
        "process_private_commit_bytes": commit,
        "wgpu_allocator": gpu,
    }));
}

fn report_gpu_live(pipeline: &crate::scene::pipeline::MultiPipeline) {
    use std::cell::Cell;
    if !crate::perf::enabled() {
        return;
    }
    thread_local! {
        static LAST: Cell<Option<crate::scene::pipeline::GpuLiveBytes>> = const { Cell::new(None) };
    }
    let now = pipeline.gpu_live_bytes();
    LAST.with(|last| {
        if last.get() == Some(now) {
            return;
        }
        last.set(Some(now));
        const MIB: f64 = 1024.0 * 1024.0;
        let mib = |bytes: u64| bytes as f64 / MIB;
        crate::perf_record!(
            "[perf] gpu-live slots={} total={:.1}MiB shadow={:.1} targets={:.1} \
text_atlas={:.1} wire_arena={:.1} block_geometry={:.1} wire_lod={:.1}",
            now.slots,
            mib(now.total()),
            mib(now.shadow),
            mib(now.render_targets),
            mib(now.text_atlas),
            mib(now.wire_arena),
            mib(now.block_geometry),
            mib(now.wire_lod),
        );
        // Exact byte counts for automated comparisons. The human-readable
        // diagnostic above remains compatible with existing traces.
        crate::perf_record!(
            "[perf] gpu-live-json {}",
            serde_json::json!({
                "schema": 1,
                "scope": "logical live resources; excludes driver heaps/alignment, staging, iced and ViewCube; Depth24Plus estimated",
                "total_bytes": now.total(),
                "categories": now,
            })
        );
    });
}

impl Scene {
    /// The model-space viewport record of the active tile.
    pub fn active_tile_vport_handle(&self) -> Option<Handle> {
        self.model_tile_vport(self.view_state.active_model_tile.get())
            .map(|value| value.handle)
    }

    fn model_tile_vport(&self, index: usize) -> Option<&document::tables::VPort> {
        let rect = self.view_state.model_tiles.borrow().get(index)?.rect;
        let lower_left = [rect.x as f64, (1.0 - rect.y - rect.height) as f64];
        let upper_right = [(rect.x + rect.width) as f64, (1.0 - rect.y) as f64];
        const EPSILON: f64 = 1e-5;
        let exact = self
            .session.document
            .vports
            .iter()
            .filter(|value| value.name.eq_ignore_ascii_case("*Active"))
            .find(|value| {
                (value.lower_left.x - lower_left[0]).abs() <= EPSILON
                    && (value.lower_left.y - lower_left[1]).abs() <= EPSILON
                    && (value.upper_right.x - upper_right[0]).abs() <= EPSILON
                    && (value.upper_right.y - upper_right[1]).abs() <= EPSILON
            });
        exact.or_else(|| {
            let center_x = (lower_left[0] + upper_right[0]) * 0.5;
            let center_y = (lower_left[1] + upper_right[1]) * 0.5;
            self.session.document
                .vports
                .iter()
                .filter(|value| {
                    value.name.eq_ignore_ascii_case("*Active")
                        && center_x >= value.lower_left.x - EPSILON
                        && center_x <= value.upper_right.x + EPSILON
                        && center_y >= value.lower_left.y - EPSILON
                        && center_y <= value.upper_right.y + EPSILON
                })
                .min_by(|left, right| {
                    let left_area = (left.upper_right.x - left.lower_left.x)
                        * (left.upper_right.y - left.lower_left.y);
                    let right_area = (right.upper_right.x - right.lower_left.x)
                        * (right.upper_right.y - right.lower_left.y);
                    left_area.total_cmp(&right_area)
                })
                .or_else(|| {
                    self.session.document
                        .vports
                        .iter()
                        .find(|value| value.name.eq_ignore_ascii_case("*Active"))
                })
        })
    }

    fn geolocation(&self) -> Option<&document::objects::GeoData> {
        use document::objects::ObjectType;

        (crate::entities::object_data::geo_objects(&self.caches.object_data_cache)
            .iter()
            .find_map(|handle| match self.session.document.objects.get(handle) {
                Some(ObjectType::GeoData(value))
                    if value.coordinate_type == 3
                        && value.reference_point.x.is_finite()
                        && value.reference_point.y.is_finite()
                        && value.reference_point.x.abs() <= 180.0
                        && value.reference_point.y.abs() <= 90.0 =>
                {
                    Some(value)
                }
                _ => None,
            })).map(|b| &**b)
    }

    fn build_lighting_cache(
        &self,
        target_block: Handle,
        frozen: &rustc_hash::FxHashSet<Handle>,
    ) -> Vec<SceneLight> {
        use document::objects::{ClassObjectData, ObjectType};

        fn converted(scene: &Scene, light: &document::entities::Light) -> Option<SceneLight> {
            if !light.status {
                return None;
            }
            let mut direction = normalized_direction(
                [
                    light.target.x - light.position.x,
                    light.target.y - light.position.y,
                    light.target.z - light.position.z,
                ],
                [0.0, 0.0, -1.0],
            );
            let color_layer = if light.light_color.rgb().is_some() {
                None
            } else {
                Some(light.common.layer.clone())
            };
            let rgba = if color_layer.is_none() {
                tess_util::aci_to_rgba(&light.light_color)
            } else {
                scene.layer_color(&light.common.layer)
            };
            let mut color = [rgba[0], rgba[1], rgba[2]];
            let mut intensity = light.intensity.max(0.0) as f32;
            let mut attenuation_type = light.attenuation_type as f32;
            let mut attenuation_start = if light.use_attenuation_limits {
                light.attenuation_start_limit as f32
            } else {
                0.0
            };
            let mut attenuation_end = if light.use_attenuation_limits {
                light.attenuation_end_limit as f32
            } else {
                0.0
            };
            let mut area_softness = 0.0_f32;
            let mut web_profile = [1.0_f32; 8];
            let mut web_rotation = [0.0_f32; 3];
            let mut web_enabled = false;
            if light.photometric_mode {
                if let Some(photo) = light.photometric_data.as_ref() {
                    let solid_angle = if light.is_spot() && light.falloff_angle > 0.0 {
                        2.0 * std::f64::consts::PI * (1.0 - (light.falloff_angle * 0.5).cos())
                    } else {
                        4.0 * std::f64::consts::PI
                    };
                    let physical = if photo.physical_intensity > 0.0 {
                        photo.physical_intensity
                    } else {
                        photo.web_flux.max(0.0)
                    };
                    let candela = match photo.physical_intensity_method {
                        1 => physical / solid_angle.max(1e-6),
                        2 => physical * photo.illuminance_distance.max(1e-6).powi(2),
                        _ => physical,
                    };
                    if candela > 0.0 && candela.is_finite() {
                        intensity *= (candela / 1500.0) as f32;
                    }
                    if photo.lamp_color_temperature >= 1000.0 {
                        let kelvin = photo.lamp_color_temperature.clamp(1000.0, 40000.0) / 100.0;
                        let red = if kelvin <= 66.0 {
                            255.0
                        } else {
                            329.698_727_446 * (kelvin - 60.0).powf(-0.133_204_759_2)
                        };
                        let green = if kelvin <= 66.0 {
                            99.470_802_586_1 * kelvin.ln() - 161.119_568_166_1
                        } else {
                            288.122_169_528_3 * (kelvin - 60.0).powf(-0.075_514_849_2)
                        };
                        let blue = if kelvin >= 66.0 {
                            255.0
                        } else if kelvin <= 19.0 {
                            0.0
                        } else {
                            138.517_731_223_1 * (kelvin - 10.0).ln() - 305.044_792_730_7
                        };
                        let lamp = [red, green, blue]
                            .map(|channel| (channel.clamp(0.0, 255.0) / 255.0) as f32);
                        for index in 0..3 {
                            color[index] *= lamp[index];
                        }
                    }
                    attenuation_type = 2.0;
                    attenuation_start = 0.0;
                    attenuation_end = 0.0;
                    area_softness = match photo.extended_light_shape {
                        1 => photo.extended_light_length,
                        2 => photo.extended_light_length.max(photo.extended_light_width),
                        3 => photo.extended_light_radius * 2.0,
                        _ => 0.0,
                    }
                    .max(0.0) as f32;
                    if photo.has_web_file {
                        if let Some(profile) = scene.photometric_web_profile(&photo.web_file) {
                            web_profile = profile;
                            web_rotation = [
                                photo.web_rotation.x as f32,
                                photo.web_rotation.y as f32,
                                photo.web_rotation.z as f32,
                            ];
                            let rotation = glam::Quat::from_euler(
                                glam::EulerRot::XYZ,
                                web_rotation[0],
                                web_rotation[1],
                                web_rotation[2],
                            );
                            direction = (rotation * glam::Vec3::from_array(direction))
                                .normalize_or(glam::Vec3::NEG_Z)
                                .to_array();
                            web_enabled = true;
                        }
                    }
                }
            }
            Some(SceneLight {
                handle: light.common.handle,
                color_layer,
                light_type: light.light_type as f32,
                position: [light.position.x, light.position.y, light.position.z],
                direction,
                color,
                intensity,
                hotspot_cos: if light.hotspot_angle > 0.0 {
                    (light.hotspot_angle * 0.5).cos() as f32
                } else {
                    1.0
                },
                falloff_cos: if light.falloff_angle > 0.0 {
                    (light.falloff_angle * 0.5).cos() as f32
                } else {
                    -1.0
                },
                attenuation_type,
                attenuation_start,
                attenuation_end,
                cast_shadows: light.cast_shadows,
                shadow_softness: light.shadow_map_softness as f32 / 255.0 + area_softness,
                shadow_map_size: u32::try_from(light.shadow_map_size.max(0)).unwrap_or(0),
                web_profile,
                web_rotation,
                web_enabled,
            })
        }

        let mut lights = Vec::new();
        for &handle in crate::entities::object_data::light_entities(&self.caches.object_data_cache) {
            if let Some(EntityType::Light(light)) = self.session.document.get_entity(handle) {
                let common = &light.common;
                if self.layer_frozen_in(&common.layer, Some(frozen))
                    || !self.belongs_to_visible_block(handle, common.owner_handle, target_block)
                {
                    continue;
                }
                if let Some(light) = converted(self, light) {
                    lights.push(light);
                }
            }
        }

        let geo = self.geolocation();
        for handle in crate::entities::object_data::sun_objects(&self.caches.object_data_cache) {
            let Some(ObjectType::ClassObject(value)) = self.session.document.objects.get(handle) else {
                continue;
            };
            let ClassObjectData::Sun(sun) = &value.data else {
                continue;
            };
            if !sun.is_on {
                continue;
            }
            let Some(geo) = geo else {
                continue;
            };
            let Some(direction) = solar_direction(sun, geo) else {
                continue;
            };
            let rgba = tess_util::aci_to_rgba(&sun.color);
            lights.push(SceneLight {
                handle: value.handle,
                color_layer: None,
                light_type: 1.0,
                position: [0.0; 3],
                direction,
                color: [rgba[0], rgba[1], rgba[2]],
                intensity: sun.intensity.max(0.0) as f32,
                hotspot_cos: 1.0,
                falloff_cos: -1.0,
                attenuation_type: 0.0,
                attenuation_start: 0.0,
                attenuation_end: 0.0,
                cast_shadows: sun.has_shadow,
                shadow_softness: sun.shadow_softness as f32 / 255.0,
                shadow_map_size: u32::try_from(sun.shadow_map_size.max(0)).unwrap_or(0),
                web_profile: [1.0; 8],
                web_rotation: [0.0; 3],
                web_enabled: false,
            });
        }
        lights
    }

    fn apply_document_lighting(
        &self,
        uniforms: &mut Uniforms,
        target_block: Handle,
        frozen: &rustc_hash::FxHashSet<Handle>,
        viewport: &ViewportInstance,
    ) {
        let key = (target_block, Self::frozen_layers_sig(frozen));
        if !self.caches.lighting_cache.borrow().contains_key(&key) {
            let lights = self.build_lighting_cache(target_block, frozen);
            self.caches.lighting_cache.borrow_mut().insert(key, lights);
        }
        let cache = self.caches.lighting_cache.borrow();
        let lights = cache.get(&key).map(Vec::as_slice).unwrap_or_default();
        let settings = self.viewport_lighting_settings(viewport);
        let visible_lights: Vec<&SceneLight> =
            lights
                .iter()
                .filter(|light| {
                    match self.session.document.get_entity(light.handle) {
                Some(EntityType::Light(entity)) => {
                    let common = &entity.common;
                    !common.invisible
                        && !self.entity_temporarily_hidden(light.handle)
                        && !self.layer_hidden(&common.layer)
                        && !self.layer_frozen_in(&common.layer, Some(frozen))
                        && self.belongs_to_visible_block(
                            light.handle,
                            common.owner_handle,
                            target_block,
                        )
                }
                Some(_) => false,
                None => self.session.document.objects.get(&light.handle).is_some_and(|object| {
                    matches!(
                        object,
                        document::objects::ObjectType::ClassObject(value)
                            if matches!(&value.data, document::objects::ClassObjectData::Sun(_))
                    ) && (!settings.sun_handle.is_valid()
                        || settings.sun_handle == light.handle)
                }),
            }
                })
                .take(4)
                .collect();
        uniforms.lighting[1..4].copy_from_slice(&settings.ambient);
        if settings.force_default || visible_lights.is_empty() {
            Self::apply_default_lighting(uniforms, &viewport.camera, settings.default_type);
            return;
        }
        let eye = [
            uniforms.eye_high[0] as f64 + uniforms.eye_low[0] as f64,
            uniforms.eye_high[1] as f64 + uniforms.eye_low[1] as f64,
            uniforms.eye_high[2] as f64 + uniforms.eye_low[2] as f64,
        ];
        uniforms.lighting[0] = visible_lights.len() as f32;
        for (index, light) in visible_lights.iter().copied().enumerate() {
            let color = light
                .color_layer
                .as_deref()
                .map(|layer| self.layer_color(layer))
                .map(|rgba| [rgba[0], rgba[1], rgba[2]])
                .unwrap_or(light.color);
            uniforms.light_position_type[index] = [
                (light.position[0] - eye[0]) as f32,
                (light.position[1] - eye[1]) as f32,
                (light.position[2] - eye[2]) as f32,
                light.light_type,
            ];
            uniforms.light_direction_intensity[index] = [
                light.direction[0],
                light.direction[1],
                light.direction[2],
                light.intensity,
            ];
            uniforms.light_color_hotspot[index] = [color[0], color[1], color[2], light.hotspot_cos];
            uniforms.light_attenuation[index] = [
                light.attenuation_type,
                light.attenuation_start,
                light.attenuation_end,
                light.falloff_cos,
            ];
            uniforms.light_web_profile_a[index].copy_from_slice(&light.web_profile[..4]);
            uniforms.light_web_profile_b[index].copy_from_slice(&light.web_profile[4..]);
            uniforms.light_web_rotation[index] = [
                light.web_rotation[0],
                light.web_rotation[1],
                light.web_rotation[2],
                light.web_enabled as u8 as f32,
            ];
        }
        if let Some((index, light)) = visible_lights
            .iter()
            .enumerate()
            .find(|(_, light)| light.cast_shadows)
        {
            let target = (viewport.camera.target - viewport.camera.eye()).as_vec3();
            let up_for = |direction: glam::Vec3| {
                if direction.z.abs() > 0.95 {
                    glam::Vec3::Y
                } else {
                    glam::Vec3::Z
                }
            };
            let radius = viewport
                .camera
                .ortho_size()
                .max(viewport.camera.distance * 0.25)
                .max(1.0);
            let shadow_view_proj = if light.light_type < 1.5 {
                let direction =
                    glam::Vec3::from_array(light.direction).normalize_or(glam::Vec3::NEG_Z);
                let light_eye = target - direction * radius * 2.0;
                let view =
                    glam::camera::rh::view::look_at_mat4(light_eye, target, up_for(direction));
                let aspect =
                    (uniforms.viewport_size[0] / uniforms.viewport_size[1].max(1.0)).max(1.0);
                let projection = glam::camera::rh::proj::directx::orthographic(
                    -radius * aspect,
                    radius * aspect,
                    -radius,
                    radius,
                    0.01,
                    radius * 5.0,
                );
                projection * view
            } else {
                let position = glam::Vec3::new(
                    uniforms.light_position_type[index][0],
                    uniforms.light_position_type[index][1],
                    uniforms.light_position_type[index][2],
                );
                let direction = if light.light_type < 2.5 {
                    (target - position).normalize_or(glam::Vec3::NEG_Z)
                } else {
                    glam::Vec3::from_array(light.direction).normalize_or(glam::Vec3::NEG_Z)
                };
                let view = glam::camera::rh::view::look_at_mat4(
                    position,
                    position + direction,
                    up_for(direction),
                );
                let fov = if light.light_type < 2.5 {
                    170.0_f32.to_radians()
                } else {
                    (2.0 * light.falloff_cos.clamp(-0.99, 0.99).acos())
                        .clamp(5.0_f32.to_radians(), 170.0_f32.to_radians())
                };
                let far = if light.attenuation_end > 0.01 {
                    light.attenuation_end
                } else {
                    radius * 5.0
                };
                glam::camera::rh::proj::directx::perspective(fov, 1.0, 0.01, far.max(0.02)) * view
            };
            uniforms.shadow_view_proj = shadow_view_proj;
            let requested_size = light.shadow_map_size.max(256) as f32;
            uniforms.shadow_params = [
                1.0,
                (2.0 / requested_size).clamp(0.0002, 0.004),
                light.shadow_softness.clamp(0.0, 2.0),
                index as f32,
            ];
        }
    }

    fn viewport_lighting_settings(&self, viewport: &ViewportInstance) -> ViewportLightingSettings {
        let ambient = |color: &AcadColor| {
            color.rgb().map_or([0.18; 3], |(r, g, b)| {
                [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
            })
        };
        let from_entity = |value: &document::entities::Viewport| ViewportLightingSettings {
            force_default: value.default_lighting,
            default_type: value.default_lighting_type,
            ambient: ambient(&value.ambient_color),
            sun_handle: value.sun_handle,
        };
        let from_table = |value: &document::tables::VPort| ViewportLightingSettings {
            force_default: value.use_default_lights,
            default_type: value.default_lighting_type,
            ambient: ambient(&value.ambient_color),
            sun_handle: value.sun_handle,
        };

        if viewport.paper_sheet {
            let handle = self.current_layout_sheet_viewport_handle();
            if let Some(EntityType::Viewport(value)) = self.session.document.get_entity(handle) {
                return from_entity(value);
            }
        } else if viewport.handle.is_valid() {
            if let Some(EntityType::Viewport(value)) = self.session.document.get_entity(viewport.handle) {
                return from_entity(value);
            }
        } else if self.session.current_layout == "Model" {
            let index = viewport.tile_idx.unwrap_or(0);
            if let Some(value) = self.model_tile_vport(index) {
                return from_table(value);
            }
        }
        ViewportLightingSettings::default()
    }

    fn viewport_display_settings(&self, viewport: &ViewportInstance) -> ViewportDisplaySettings {
        // What lies behind a viewport depends on what the viewport is. The
        // full-canvas paper sheet shows the desk, and the page is drawn on top
        // of it by `paper_sheet_fill` — give the desk the page's own colour and
        // the edge disappears into a same-coloured surround that no amount of
        // zooming out reveals. A floating viewport sits ON that sheet, so it
        // paints no canvas at all; anything else would erase the page beneath
        // it. Only model space clears to the editor background.
        let canvas_background = if viewport.paper_sheet {
            self.view_state.desk_bg_color
        } else if self.session.current_layout != "Model" {
            // This viewport paints no canvas of its own (`skip_background`),
            // but shading and fog still blend toward whatever is behind it —
            // and behind a floating viewport is the page.
            self.view_state.paper_bg_color
        } else {
            self.view_state.bg_color
        };
        let build = |visual_style_handle: Handle,
                     brightness: f64,
                     contrast: f64,
                     background_handle: Handle| {
            let visual_style = resolve_visual_style_handle(&self.session.document, visual_style_handle);
            let mut background = self.viewport_background(background_handle, canvas_background, 0);
            self.apply_document_render_environment(&mut background);
            ViewportDisplaySettings {
                visual_style,
                brightness: (brightness as f32 / 10.0).clamp(-1.0, 1.0),
                contrast: (contrast as f32 / 10.0).clamp(-1.0, 1.0),
                background,
            }
        };

        if viewport.paper_sheet {
            let handle = self.current_layout_sheet_viewport_handle();
            if let Some(EntityType::Viewport(value)) = self.session.document.get_entity(handle) {
                // The sheet keeps its page and desk: a paper-space view's
                // background is kept with the layout but not drawn.
                return build(
                    value.visual_style_handle,
                    value.brightness,
                    value.contrast,
                    Handle::NULL,
                );
            }
        } else if viewport.handle.is_valid() {
            if let Some(EntityType::Viewport(value)) = self.session.document.get_entity(viewport.handle) {
                let flat = value.render_mode == document::entities::ViewportRenderMode::Wireframe2D;
                return build(
                    value.visual_style_handle,
                    value.brightness,
                    value.contrast,
                    if flat {
                        Handle::NULL
                    } else {
                        value.background_handle
                    },
                );
            }
        } else if self.session.current_layout == "Model" {
            let index = viewport.tile_idx.unwrap_or(0);
            if let Some(value) = self.model_tile_vport(index) {
                // A 2D wireframe view shows no background, as in the reference.
                let flat = self.view_state.model_tiles.borrow().get(index).is_some_and(|tile| {
                    tile.render_mode == document::entities::ViewportRenderMode::Wireframe2D
                });
                return build(
                    value.visual_style_handle,
                    value.brightness,
                    value.contrast,
                    if flat {
                        Handle::NULL
                    } else {
                        value.background_handle
                    },
                );
            }
        }

        let mut background = ViewportBackgroundSettings::canvas(canvas_background);
        self.apply_document_render_environment(&mut background);
        ViewportDisplaySettings {
            background,
            ..ViewportDisplaySettings::default()
        }
    }

    fn packed_background_color(color: u32) -> [f32; 4] {
        [
            ((color >> 16) & 0xff) as f32 / 255.0,
            ((color >> 8) & 0xff) as f32 / 255.0,
            (color & 0xff) as f32 / 255.0,
            1.0,
        ]
    }

    fn background_image(
        &self,
        reference: &str,
    ) -> Option<crate::scene::model::image_model::DecodedImage> {
        let reference = reference.trim();
        if reference.is_empty() {
            return None;
        }
        if let Some(cached) = self.memos.background_image_cache.borrow().get(reference) {
            return cached.clone();
        }
        let image = self.resolve_background_image_uncached(reference);
        self.memos.background_image_cache
            .borrow_mut()
            .insert(reference.to_string(), image.clone());
        image
    }

    fn resolve_background_image_uncached(
        &self,
        reference: &str,
    ) -> Option<crate::scene::model::image_model::DecodedImage> {
        if reference.starts_with("http://") || reference.starts_with("https://") {
            return crate::scene::model::image_model::resolve_image(reference);
        }
        let normalized = reference.replace('\\', "/");
        let source = std::path::PathBuf::from(&normalized);
        let mut candidates = Vec::new();
        let allowed = crate::servers::allowed(reference);
        if source.is_absolute() && allowed {
            candidates.push(source.clone());
        }
        if let Some(base) = self.models.material_base_dir.as_deref() {
            if allowed {
                candidates.push(base.join(&source));
            }
            if let Some(name) = source.file_name() {
                candidates.push(base.join(name));
                for folder in [
                    "Textures",
                    "textures",
                    "Materials",
                    "materials",
                    "Environments",
                    "environments",
                    "Render",
                    "render",
                ] {
                    candidates.push(base.join(folder).join(name));
                }
            }
        }
        candidates
            .into_iter()
            .find(|path| path.is_file())
            .and_then(|path| {
                crate::scene::model::image_model::resolve_image(&path.to_string_lossy())
            })
    }

    fn photometric_web_profile(&self, reference: &str) -> Option<[f32; 8]> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (self, reference);
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let reference = reference.trim();
            if reference.is_empty() {
                return None;
            }
            let source = std::path::PathBuf::from(reference.replace('\\', "/"));
            let mut candidates = Vec::new();
            let allowed = crate::servers::allowed(reference);
            if source.is_absolute() && allowed {
                candidates.push(source.clone());
            }
            if let Some(base) = self.models.material_base_dir.as_deref() {
                if allowed {
                    candidates.push(base.join(&source));
                }
                if let Some(name) = source.file_name() {
                    candidates.push(base.join(name));
                    for folder in [
                        "Photometric",
                        "photometric",
                        "Web",
                        "web",
                        "Lights",
                        "lights",
                    ] {
                        candidates.push(base.join(folder).join(name));
                    }
                }
            }
            let path = candidates.into_iter().find(|path| path.is_file())?;
            let contents = std::fs::read_to_string(path).ok()?;
            let tilt_start = contents
                .lines()
                .position(|line| line.trim_start().to_ascii_uppercase().starts_with("TILT="))?;
            let lines: Vec<&str> = contents.lines().collect();
            let tilt = lines[tilt_start]
                .trim()
                .split_once('=')
                .map(|(_, value)| value.trim().to_ascii_uppercase())?;
            if tilt != "NONE" && tilt != "INCLUDE" {
                return None;
            }
            let values: Vec<f64> = lines[tilt_start + 1..]
                .iter()
                .flat_map(|line| {
                    line.split(|character: char| character.is_whitespace() || character == ',')
                })
                .filter(|token| !token.is_empty())
                .filter_map(|token| token.parse::<f64>().ok())
                .collect();
            let mut cursor = 0usize;
            if tilt == "INCLUDE" {
                let angle_count = values.get(cursor + 1).copied()?.round() as usize;
                cursor = cursor.checked_add(2 + angle_count.checked_mul(2)?)?;
            }
            let header = values.get(cursor..cursor + 13)?;
            let candela_multiplier = header[2].max(0.0);
            let vertical_count = header[3].round() as usize;
            let horizontal_count = header[4].round() as usize;
            if vertical_count < 2
                || horizontal_count == 0
                || vertical_count > 4096
                || horizontal_count > 4096
            {
                return None;
            }
            cursor += 13;
            let vertical = values.get(cursor..cursor + vertical_count)?;
            cursor += vertical_count;
            cursor += horizontal_count;
            let candela_count = vertical_count.checked_mul(horizontal_count)?;
            let candela = values.get(cursor..cursor + candela_count)?;
            let sample_row = |row: &[f64], angle: f64| {
                if angle <= vertical[0] {
                    return row[0];
                }
                if angle >= vertical[vertical_count - 1] {
                    return row[vertical_count - 1];
                }
                let upper = vertical.partition_point(|candidate| *candidate < angle);
                let lower = upper.saturating_sub(1);
                let span = (vertical[upper] - vertical[lower]).max(1e-9);
                let amount = (angle - vertical[lower]) / span;
                row[lower] + (row[upper] - row[lower]) * amount
            };
            let mut profile = [0.0_f32; 8];
            for (sample, value) in profile.iter_mut().enumerate() {
                let angle = sample as f64 * 180.0 / 7.0;
                let sum = candela
                    .chunks_exact(vertical_count)
                    .map(|row| sample_row(row, angle))
                    .sum::<f64>();
                *value = (sum * candela_multiplier / horizontal_count as f64).max(0.0) as f32;
            }
            let peak = profile.iter().copied().fold(0.0_f32, f32::max);
            if !peak.is_finite() || peak <= 1e-9 {
                return None;
            }
            for value in &mut profile {
                *value = (*value / peak).clamp(0.0, 1.0);
            }
            Some(profile)
        }
    }

    fn resolve_document_render_environment(&self) -> CachedDocumentRenderEnvironment {
        use document::objects::{ClassObjectData, ObjectType};

        let mut result = CachedDocumentRenderEnvironment::default();

        let (environment, preset) =
            if crate::entities::object_data::cache_is_prepared(&self.caches.object_data_cache) {
                let env =
                    crate::entities::object_data::render_environments(&self.caches.object_data_cache)
                        .iter()
                        .find_map(|handle| match self.session.document.objects.get(handle) {
                            Some(ObjectType::ClassObject(value)) => match &value.data {
                                ClassObjectData::RenderEnvironment(environment) => {
                                    Some((*handle, environment))
                                }
                                _ => None,
                            },
                            _ => None,
                        })
                        .map(|(_, environment)| environment);

                let pre = crate::entities::object_data::render_settings(&self.caches.object_data_cache)
                    .iter()
                    .filter_map(|handle| match self.session.document.objects.get(handle) {
                        Some(ObjectType::ClassObject(value)) => {
                            let settings = match &value.data {
                                ClassObjectData::RenderSettings(settings) => settings,
                                ClassObjectData::MentalRayRenderSettings(settings) => {
                                    &settings.base
                                }
                                ClassObjectData::RapidRtRenderSettings(settings) => &settings.base,
                                _ => return None,
                            };
                            (settings.environment_image_enabled
                                && !settings.environment_image_filename.is_empty())
                            .then_some((*handle, settings))
                        }
                        _ => None,
                    })
                    .min_by_key(|(handle, settings)| (!settings.has_predefined, handle.value()))
                    .map(|(_, settings)| settings);

                (env, pre)
            } else {
                let mut best_env: Option<(
                    document::Handle,
                    &document::objects::RenderEnvironment,
                )> = None;
                let mut best_preset: Option<(
                    document::Handle,
                    &document::objects::RenderSettings,
                )> = None;

                for (handle, object) in &self.session.document.objects {
                    if let ObjectType::ClassObject(value) = object {
                        match &value.data {
                            ClassObjectData::RenderEnvironment(env) => {
                                if best_env
                                    .as_ref()
                                    .is_none_or(|(best_h, _)| handle.value() < best_h.value())
                                {
                                    best_env = Some((*handle, env));
                                }
                            }
                            ClassObjectData::RenderSettings(settings) => {
                                if settings.environment_image_enabled
                                    && !settings.environment_image_filename.is_empty()
                                {
                                    let key = (!settings.has_predefined, handle.value());
                                    if best_preset.as_ref().is_none_or(|(best_h, best_s)| {
                                        key < (!best_s.has_predefined, best_h.value())
                                    }) {
                                        best_preset = Some((*handle, settings));
                                    }
                                }
                            }
                            ClassObjectData::MentalRayRenderSettings(settings) => {
                                let base = &settings.base;
                                if base.environment_image_enabled
                                    && !base.environment_image_filename.is_empty()
                                {
                                    let key = (!base.has_predefined, handle.value());
                                    if best_preset.as_ref().is_none_or(|(best_h, best_s)| {
                                        key < (!best_s.has_predefined, best_h.value())
                                    }) {
                                        best_preset = Some((*handle, base));
                                    }
                                }
                            }
                            ClassObjectData::RapidRtRenderSettings(settings) => {
                                let base = &settings.base;
                                if base.environment_image_enabled
                                    && !base.environment_image_filename.is_empty()
                                {
                                    let key = (!base.has_predefined, handle.value());
                                    if best_preset.as_ref().is_none_or(|(best_h, best_s)| {
                                        key < (!best_s.has_predefined, best_h.value())
                                    }) {
                                        best_preset = Some((*handle, base));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                (
                    best_env.map(|(_, env)| env),
                    best_preset.map(|(_, pre)| pre),
                )
            };

        if let Some(environment) = environment {
            if environment.fog_enabled {
                let fog_color = [
                    environment.fog_color[0] as f32 / 255.0,
                    environment.fog_color[1] as f32 / 255.0,
                    environment.fog_color[2] as f32 / 255.0,
                    1.0,
                ];
                let normalized_density = |density: f64| {
                    let density = density.max(0.0) as f32;
                    if density > 1.0 {
                        (density / 100.0).clamp(0.0, 1.0)
                    } else {
                        density.clamp(0.0, 1.0)
                    }
                };
                let fog_params = [
                    1.0,
                    environment.fog_background_enabled as u8 as f32,
                    normalized_density(environment.fog_density_near),
                    normalized_density(environment.fog_density_far),
                ];
                let near = environment.fog_distance_near.max(0.0) as f32;
                let far = environment.fog_distance_far.max(near as f64 + 1e-6) as f32;
                let fog_distances = [near, far, 0.0, 0.0];
                result.fog = Some((fog_color, fog_params, fog_distances));
            }
            if environment.environment_image_enabled {
                if let Some(image) = self.background_image(&environment.environment_image_filename)
                {
                    result.environment = Some(([1.0, 0.0, 0.25, 0.35], image));
                }
            }
        }

        if let Some(settings) = preset {
            if let Some(image) = self.background_image(&settings.environment_image_filename) {
                result.preset_environment = Some(([1.0, 0.0, 0.25, 0.35], image));
            }
        }

        result
    }

    fn apply_document_render_environment(&self, background: &mut ViewportBackgroundSettings) {
        let key = (self.epochs.geometry_epoch, self.session.document.objects.len());
        let needs_build = match self.caches.document_render_env_cache.borrow().as_ref() {
            Some((epoch, len, _)) => *epoch != key.0 || *len != key.1,
            None => true,
        };
        if needs_build {
            let env = self.resolve_document_render_environment();
            *self.caches.document_render_env_cache.borrow_mut() = Some((key.0, key.1, env));
        }

        let cache = self.caches.document_render_env_cache.borrow();
        let (_, _, env) = cache.as_ref().unwrap();

        if let Some((color, params, distances)) = env.fog {
            background.fog_color = color;
            background.fog_params = params;
            background.fog_distances = distances;
        }

        if background.environment.is_none() {
            if let Some((params, image)) = &env.environment {
                background.environment_params = *params;
                background.environment = Some(image.clone());
            } else if let Some((params, image)) = &env.preset_environment {
                background.environment_params = *params;
                background.environment = Some(image.clone());
            }
        }
    }

    fn viewport_background(
        &self,
        handle: Handle,
        canvas: [f32; 4],
        depth: usize,
    ) -> ViewportBackgroundSettings {
        use document::objects::{ClassObjectData, ObjectType};

        if depth > 4 || !handle.is_valid() {
            return ViewportBackgroundSettings::canvas(canvas);
        }
        let Some(ObjectType::ClassObject(value)) = self.session.document.objects.get(&handle) else {
            return ViewportBackgroundSettings::canvas(canvas);
        };
        match &value.data {
            ClassObjectData::SolidBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(Self::packed_background_color(
                    background.color,
                ));
                result.params[0] = 1.0;
                result
            }
            ClassObjectData::GradientBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(canvas);
                result.colors[0] = Self::packed_background_color(background.color_top);
                result.colors[1] = Self::packed_background_color(background.color_middle);
                result.colors[2] = Self::packed_background_color(background.color_bottom);
                result.base = result.colors[1];
                result.params = [
                    2.0,
                    background.horizon as f32,
                    background.height as f32,
                    // Stored in degrees.
                    (background.rotation as f32).to_radians(),
                ];
                result
            }
            ClassObjectData::GroundPlaneBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(canvas);
                result.colors[0] = Self::packed_background_color(background.color_sky_zenith);
                result.colors[1] = Self::packed_background_color(background.color_sky_horizon);
                result.colors[2] =
                    Self::packed_background_color(background.color_underground_horizon);
                result.colors[3] =
                    Self::packed_background_color(background.color_underground_azimuth);
                result.colors[4] = Self::packed_background_color(background.color_near);
                result.base = Self::packed_background_color(background.color_far);
                result.params[0] = 3.0;
                result
            }
            ClassObjectData::ImageBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(canvas);
                if let Some(image) = self.background_image(&background.filename) {
                    result.image_params = [
                        background.fit_to_screen as u8 as f32,
                        background.maintain_aspect_ratio as u8 as f32,
                        background.use_tiling as u8 as f32,
                        image.width as f32 / image.height.max(1) as f32,
                    ];
                    // Offset, then the image's size in pixels at its scale:
                    // an image not fitted to the screen keeps its pixel size.
                    result.image_transform = [
                        background.offset.x as f32,
                        background.offset.y as f32,
                        background.scale.x as f32 * image.width as f32,
                        background.scale.y as f32 * image.height as f32,
                    ];
                    result.params[0] = 4.0;
                    result.image = Some(image);
                }
                result
            }
            ClassObjectData::IblBackground(background) => {
                let mut result =
                    self.viewport_background(background.secondary_background, canvas, depth + 1);
                if background.enabled {
                    if let Some(environment) = self.background_image(&background.name) {
                        result.environment_params = [1.0, background.rotation as f32, 0.25, 0.35];
                        if background.display_image {
                            result.params = [5.0, 0.0, 0.0, background.rotation as f32];
                            result.image_params[3] =
                                environment.width as f32 / environment.height.max(1) as f32;
                            result.image = Some(environment.clone());
                        }
                        result.environment = Some(environment);
                    }
                }
                result
            }
            ClassObjectData::SkyLightBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(canvas);
                result.colors[0] = [0.18, 0.42, 0.78, 1.0];
                result.colors[1] = [1.0, 0.92, 0.72, 0.0];
                result.colors[2] = [0.78, 0.86, 0.95, 1.0];
                result.base = result.colors[2];
                result.params[0] = 6.0;
                if let Some(ObjectType::ClassObject(value)) =
                    self.session.document.objects.get(&background.sun)
                {
                    if let ClassObjectData::Sun(sun) = &value.data {
                        if sun.is_on {
                            if let Some(direction) =
                                self.geolocation().and_then(|geo| solar_direction(sun, geo))
                            {
                                result.params[1..4].copy_from_slice(&[
                                    -direction[0],
                                    -direction[1],
                                    -direction[2],
                                ]);
                                let color = tess_util::aci_to_rgba(&sun.color);
                                result.colors[1] =
                                    [color[0], color[1], color[2], sun.intensity.max(0.0) as f32];
                            }
                        }
                    }
                }
                result
            }
            _ => ViewportBackgroundSettings::canvas(canvas),
        }
    }

    fn apply_default_lighting(uniforms: &mut Uniforms, camera: &Camera, default_type: i16) {
        let count = if default_type == 0 { 1 } else { 2 };
        uniforms.lighting[0] = count as f32;
        for ambient in &mut uniforms.lighting[1..4] {
            *ambient = ambient.max(DEFAULT_AMBIENT);
        }
        for (index, (view_direction, two_light_intensity)) in
            DEFAULT_LIGHTS.into_iter().take(count).enumerate()
        {
            let toward_source = (camera.rotation * view_direction).normalize_or_zero();
            let intensity = if count == 1 {
                0.85
            } else {
                two_light_intensity
            };
            uniforms.light_position_type[index][3] = 1.0;
            uniforms.light_direction_intensity[index] = [
                -toward_source.x,
                -toward_source.y,
                -toward_source.z,
                intensity,
            ];
            uniforms.light_color_hotspot[index] = [1.0, 1.0, 1.0, 1.0];
            uniforms.light_attenuation[index][3] = -1.0;
        }
    }

    /// Returns (entity_color, pattern_length, pattern, line_weight_px, aci).
    pub(in crate::scene) fn render_style(
        &self,
        e: &EntityType,
    ) -> ([f32; 4], f32, [f32; 8], f32, u8) {
        let (color, pl, pat, lw, aci) = render_style_for(&self.session.document, e);
        let bg = self.current_bg();
        // Objects on a locked layer are dimmed toward the background so they
        // read as "not editable" (they stay visible and snappable).
        let adapted = adapt_to_bg(color, bg);
        let final_color = if layer_locked(&self.session.document, e) {
            crate::scene::cache::block_cache::layer_lock_fade(adapted, bg, self.display_options())
        } else {
            adapted
        };
        (final_color, pl, pat, lw, aci)
    }

    /// How many wire sets one frame of the shown layout draws at most: the
    /// sheet's and one for every content viewport, each of which can have a
    /// set of its own (a scale, a set of frozen layers). A cache of the
    /// copies made from those sets has to hold that many, or it empties and
    /// fills again on every frame, as the resident sets did (#1769).
    pub(in crate::scene) fn frame_wire_set_count(&self) -> usize {
        if self.session.current_layout == "Model" {
            1
        } else {
            self.paper_viewport_handles().2.len() + 1
        }
    }

    /// Entries the display plot style caches hold before they are emptied:
    /// every set of a frame, and the shared base its viewports draw.
    fn display_style_cache_limit(&self) -> usize {
        DISPLAY_STYLE_CACHE_LIMIT.max(self.frame_wire_set_count() + 2)
    }

    fn display_plot_style(&self) -> Option<Arc<crate::catalog::plot_style::PlotStyleTable>> {
        // Model has a page setup of its own, so it can show its plot styles too.
        let settings = self.session.effective_plot_settings()?;
        if !settings.flags.show_plot_styles || settings.current_style_sheet.is_empty() {
            return None;
        }
        let key = (
            self.session.current_layout.clone(),
            settings.current_style_sheet.to_ascii_lowercase(),
        );
        if let Some(style) = self.memos.display_plot_style_cache.borrow().get(&key) {
            return style.clone();
        }
        let base = crate::entities::common::drawing_dir(&self.session.document);
        let style = crate::catalog::plot_style::PlotStyleTable::load_named_at(
            &settings.current_style_sheet,
            base,
        )
        .ok()
        .map(Arc::new);
        self.memos.display_plot_style_cache
            .borrow_mut()
            .insert(key, style.clone());
        style
    }

    /// Give `color`, drawn for colour index `aci`, the displayed plot style's
    /// colour and screening. A colour faded toward the background (a locked
    /// layer, a reference, REFEDIT) keeps its fade: the style's colour is
    /// faded by the same share, `fade` when given, else the share `color`
    /// shows. Returns that share, for the glyphs of the same wire.
    fn apply_display_plot_style(
        &self,
        color: &mut [f32; 4],
        aci: u8,
        style: &crate::catalog::plot_style::PlotStyleTable,
        fade: Option<f32>,
    ) -> Option<f32> {
        if aci == 0 {
            return None;
        }
        let background = if self.session.current_layout == "Model" {
            self.view_state.bg_color
        } else {
            self.view_state.paper_bg_color
        };
        let fade = fade.or_else(|| index_fade_share(*color, aci, background));
        if let Some(rgb) = style.resolve_color(aci) {
            color[..3].copy_from_slice(&rgb);
        }
        let screening = style.resolve_screening(aci);
        for (channel, paper) in color[..3].iter_mut().zip(background[..3].iter()) {
            *channel = *channel * screening + *paper * (1.0 - screening);
            if let Some(share) = fade {
                *channel = *channel * (1.0 - share) + *paper * share;
            }
        }
        fade
    }

    fn display_styled_wires(
        &self,
        source: Arc<Vec<WireModel>>,
        source_gen: u64,
    ) -> (Arc<Vec<WireModel>>, u64) {
        let Some(style) = self.display_plot_style() else {
            return (source, source_gen);
        };
        let key = (source_gen, style.name.to_ascii_lowercase());
        if let Some((gen, wires)) = self.caches.styled_wire_cache.borrow().get(&key) {
            return (Arc::clone(wires), *gen);
        }
        // A repeated block's further copies are stubs drawn from their
        // prototype: the prototype is recoloured once and every copy keeps
        // pointing at it, so each copy takes the style (#2030) without being
        // expanded into wires of its own. Expanding them made a copy of every
        // block placement for each viewport of a sheet.
        let mut prototypes = rustc_hash::FxHashMap::default();
        let mut wires = source.as_ref().clone();
        for wire in &mut wires {
            self.display_style_wire(wire, &style, &mut prototypes);
        }
        let wires = Arc::new(wires);
        let gen = crate::scene::WIRE_CONTENT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let limit = self.display_style_cache_limit();
        let mut cache = self.caches.styled_wire_cache.borrow_mut();
        if cache.len() >= limit {
            cache.clear();
        }
        cache.insert(key, (gen, Arc::clone(&wires)));
        (wires, gen)
    }

    /// [`Scene::display_styled_wires`] for the plain points of a set.
    fn display_styled_points(
        &self,
        points: Arc<crate::scene::point_table::PointTable>,
    ) -> Arc<crate::scene::point_table::PointTable> {
        let Some(style) = self.display_plot_style().filter(|_| !points.is_empty()) else {
            return points;
        };
        let name = style.name.to_ascii_lowercase();
        self.derived_points(points, ("plot style", name), |points| {
            points.restyled(|template| {
                self.display_style_wire(template, &style, &mut Default::default());
            })
        })
    }

    /// The points of a sheet that go under or over its content viewports.
    fn split_points(
        &self,
        points: Arc<crate::scene::point_table::PointTable>,
        split: &crate::scene::paper::SheetSplit,
        over: bool,
    ) -> Arc<crate::scene::point_table::PointTable> {
        self.derived_points(points, ("sheet split", split.key, over), |points| {
            points.without(|row| split.is_over(row.handle.value()) != over)
        })
    }

    /// [`Scene::display_styled_wires`] for wires no other view shares: a
    /// view's overlay, recoloured in place.
    fn display_styled_overlay(&self, mut wires: Vec<WireModel>) -> Vec<WireModel> {
        if let Some(style) = self.display_plot_style() {
            let mut prototypes = rustc_hash::FxHashMap::default();
            for wire in &mut wires {
                self.display_style_wire(wire, &style, &mut prototypes);
            }
        }
        wires
    }

    /// [`Scene::display_styled_wires`] for one wire: a stub is given its
    /// prototype recoloured (once for every copy that `prototypes` has seen
    /// it in), any other wire its style's colour, lineweight and fill.
    fn display_style_wire(
        &self,
        wire: &mut WireModel,
        style: &crate::catalog::plot_style::PlotStyleTable,
        prototypes: &mut rustc_hash::FxHashMap<*const Vec<WireModel>, Arc<Vec<WireModel>>>,
    ) {
        if let Some(stub) = wire.stub().cloned() {
            let key = Arc::as_ptr(&stub.prototype);
            let styled = match prototypes.get(&key) {
                Some(styled) => Arc::clone(styled),
                None => {
                    let mut copy = stub.prototype.as_ref().clone();
                    for child in &mut copy {
                        self.display_style_wire(child, style, prototypes);
                    }
                    let copy = Arc::new(copy);
                    prototypes.insert(key, Arc::clone(&copy));
                    copy
                }
            };
            wire.set_stub(Some(Arc::new(crate::scene::model::instance_model::InstanceStub {
                prototype: styled,
                delta: stub.delta,
                depth_delta: stub.depth_delta,
                linear: stub.linear,
            })));
            return;
        }
        let fade = self.apply_display_plot_style(&mut wire.color, wire.aci, style, None);
        if wire.aci > 0 {
            if wire.fill_is_2d_solid
                && style
                    .aci_entries
                    .get(wire.aci as usize)
                    .is_some_and(|entry| (65..=72).contains(&entry.fill_style))
                && (!wire.fill_tris.is_empty() || !wire.fill_tris_low.is_empty())
            {
                wire.fill_tris.clear();
                wire.fill_tris_low.clear();
            }
            if let Some(mm) = style.resolve_lineweight(wire.aci) {
                wire.line_weight_px = mm * MM_TO_PX;
            }
            let aci = wire.aci;
            // Reaching the glyphs mutably copies the wire's shared geometry:
            // only a wire that has glyphs pays it. A run of a colour of its
            // own fades as the text does.
            if !wire.text_verts.is_empty() {
                for vertex in &mut wire.text_verts {
                    self.apply_display_plot_style(&mut vertex.color, aci, style, fade);
                }
            }
        }
    }

    fn display_styled_hatches(
        &self,
        source: Arc<Vec<HatchModel>>,
        wire_fills: Option<&Arc<Vec<HatchModel>>>,
        pattern_scale: f32,
    ) -> Arc<Vec<HatchModel>> {
        let Some(style) = self.display_plot_style() else {
            return source;
        };
        // A floating viewport camera edit advances the document epoch,
        // but the world-space fills themselves have no camera. Keep their
        // exact source, plot style and (for fill overrides) pattern scale
        // in the key. An edit of anything else ends the camera-only run.
        let epoch = self.epochs.viewport_frame_epoch(Handle::NULL);
        let overrides_fill = style.aci_entries.iter().any(|entry| (64..=72).contains(&entry.fill_style));
        let key = (
            epoch,
            Arc::as_ptr(&source) as usize,
            wire_fills.map_or(0, |fills| Arc::as_ptr(fills) as usize),
            style.name.to_ascii_lowercase(),
            if overrides_fill { pattern_scale.to_bits() } else { 0 },
        );
        if let Some(hatches) = self.caches.styled_hatch_cache.borrow().get(&key) {
            return Arc::clone(&hatches.models);
        }
        let mut hatches = source.as_ref().clone();
        for hatch in &mut hatches {
            let fade = self.apply_display_plot_style(&mut hatch.color, hatch.aci, &style, None);
            if hatch.aci > 0 {
                if matches!(
                    hatch.pattern,
                    crate::scene::model::hatch_model::HatchPattern::Solid
                ) {
                    if let Some(fill_style) =
                        style.aci_entries.get(hatch.aci as usize).and_then(|entry| {
                            crate::scene::model::hatch_model::plot_style_fill_pattern(
                                entry.fill_style,
                            )
                        })
                    {
                        hatch.pattern = fill_style;
                        hatch.scale = pattern_scale;
                    }
                }
                if let Some(mm) = style.resolve_lineweight(hatch.aci) {
                    hatch.line_weight_px = mm * MM_TO_PX;
                }
                if let crate::scene::model::hatch_model::HatchPattern::Gradient { color2, .. } =
                    &mut hatch.pattern
                {
                    self.apply_display_plot_style(color2, hatch.aci, &style, fade);
                }
            }
        }
        if let Some(wire_fills) = wire_fills {
            hatches.extend(wire_fills.iter().cloned());
        }
        let hatches = Arc::new(hatches);
        let limit = self.display_style_cache_limit() * 2;
        let mut cache = self.caches.styled_hatch_cache.borrow_mut();
        cache.retain(|(stamp, _, _, _, _), _| *stamp == epoch);
        if cache.len() >= limit {
            cache.clear();
        }
        cache.insert(key, crate::scene::StyledHatches {
            _source: Arc::downgrade(&source),
            _fills: wire_fills.map(Arc::downgrade),
            models: Arc::clone(&hatches),
        });
        hatches
    }

    fn display_styled_wire_fills(
        &self,
        wires: &Arc<Vec<WireModel>>,
        source_gen: u64,
        pattern_scale: f32,
    ) -> Option<Arc<Vec<HatchModel>>> {
        let Some(style) = self.display_plot_style() else {
            return None;
        };
        // Only a patterned plot style can turn a solid wire into a hatch.
        // In particular a plain monochrome sheet need not scan every wire
        // each time the viewport's effective scale changes.
        if !style.aci_entries.iter().any(|entry| (65..=72).contains(&entry.fill_style)) {
            return None;
        }
        // Depth generation rides in the key: the fills below compose their
        // depth from the live depth map, which can move independently of the
        // wire set (a DRAWORDER edit re-ranks without retessellating).
        let key = (
            source_gen,
            style.name.to_ascii_lowercase(),
            pattern_scale.to_bits(),
            self.draw_depth_generation(),
        );
        if let Some(hatches) = self.caches.styled_wire_fill_cache.borrow().get(&key) {
            return Some(Arc::clone(hatches));
        }
        let depths = self.draw_depth_map();
        let mut hatches = Vec::new();
        for wire in wires
            .iter()
            .filter(|wire| wire.fill_is_2d_solid && wire.aci > 0)
        {
            let Some(pattern) = style.aci_entries.get(wire.aci as usize).and_then(|entry| {
                (65..=72)
                    .contains(&entry.fill_style)
                    .then(|| {
                        crate::scene::model::hatch_model::plot_style_fill_pattern(entry.fill_style)
                    })
                    .flatten()
            }) else {
                continue;
            };
            let mut color = wire.color;
            self.apply_display_plot_style(&mut color, wire.aci, &style, None);
            let line_weight_px = style
                .resolve_lineweight(wire.aci)
                .map(|mm| mm * MM_TO_PX)
                .unwrap_or(wire.line_weight_px);
            for (triangle_index, triangle) in wire.fill_tris.chunks_exact(3).enumerate() {
                let mut boundary = Vec::with_capacity(4);
                for (point_index, point) in triangle.iter().enumerate() {
                    let index = triangle_index * 3 + point_index;
                    let low = wire.fill_tris_low.get(index).copied().unwrap_or([0.0; 3]);
                    boundary.push([point[0] + low[0], point[1] + low[1]]);
                }
                boundary.push(boundary[0]);
                hatches.push(HatchModel {
                    entity: None,
                    effective_layer: wire.effective_layer().cloned(),
                    pattern_origin: None,
                    render_instance: wire.render_instance.as_deref().copied(),
                    world_origin: [0.0, 0.0],
                    boundary: Arc::new(boundary),
                    boundary_wcs: None,
                    fill_plane: None,
                    fill_plane_boundary: None,
                    boundary_exterior: None,
                    boundary_sources: None,
                    boundary_paths: None,
                    style: document::entities::HatchStyleType::Normal,
                    pattern: pattern.clone(),
                    name: "PLOTSTYLE".to_string(),
                    color,
                    aci: 0,
                    line_weight_px,
                    angle_offset: 0.0,
                    scale: pattern_scale,
                    // Compose against the scene graph exactly like the wire
                    // pipeline does. The raw depth_override is a per-block
                    // child label (or None for top-level wires) — either way
                    // it would place the fill outside its host's depth band
                    // and let sibling wipes/masks bury it.
                    draw_depth: crate::scene::pipeline::wire_gpu::wire_draw_depth(wire, &depths),
                });
            }
        }
        let hatches = Arc::new(hatches);
        let limit = self.display_style_cache_limit();
        let mut cache = self.caches.styled_wire_fill_cache.borrow_mut();
        if cache.len() >= limit {
            cache.clear();
        }
        cache.insert(key, Arc::clone(&hatches));
        Some(hatches)
    }
}

/// Whether a named layer is currently locked (safe from parallel tessellation).
pub(in crate::scene) fn layer_locked_by_name(document: &Document, layer: &str) -> bool {
    document
        .layers
        .get(layer)
        .is_some_and(|l| l.is_locked())
}

/// Whether an entity sits on a locked layer (via the document's layer table).
/// Document-only so it is safe from the parallel tessellation path.
pub(in crate::scene) fn layer_locked(document: &Document, e: &EntityType) -> bool {
    layer_locked_by_name(document, &e.common().layer)
}

// ── Document-only render-style helpers (no &self, safe to call from parallel contexts) ──

/// Resolves the effective linetype name for an entity, falling back to the
/// layer's linetype when the entity's own linetype is "ByLayer".
pub(in crate::scene) fn linetype_name_for<'a>(
    document: &'a Document,
    e: &'a EntityType,
) -> &'a str {
    linetype_name_for_viewport(document, e, None)
}

pub(in crate::scene) fn linetype_name_for_viewport<'a>(
    document: &'a Document,
    e: &'a EntityType,
    viewport: Option<Handle>,
) -> &'a str {
    linetype_name_for_common_viewport(document, e.common(), viewport)
}

/// Returns `(entity_color, pattern_length, pattern, line_weight_px, aci)` for
/// an entity, resolving ByLayer color and linetype from the document.
pub(in crate::scene) fn render_style_for(
    document: &Document,
    e: &EntityType,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    render_style_for_viewport(document, e, None)
}

/// A viewport layer colour override as the format packs it (code 420): the
/// top byte says what follows — 0xC3 an index colour in the low byte, 0xC2 a
/// 24-bit true colour, 0xC0 / 0xC1 ByLayer / ByBlock. A bare 24-bit value is
/// read as true colour.
pub fn layer_override_color(value: i32) -> AcadColor {
    match (value as u32) >> 24 {
        0xC0 => AcadColor::ByLayer,
        0xC1 => AcadColor::ByBlock,
        0xC3 => AcadColor::Index((value & 0xFF) as u8),
        _ => AcadColor::from_true_color_value(value),
    }
}

/// [`layer_override_color`] the other way round; `None` for a colour an
/// override cannot hold.
pub fn pack_layer_override_color(color: &AcadColor) -> Option<i32> {
    let packed = match color {
        AcadColor::Index(index) => 0xC300_0000u32 | *index as u32,
        AcadColor::Rgb { r, g, b } => {
            0xC200_0000u32 | (*r as u32) << 16 | (*g as u32) << 8 | *b as u32
        }
        _ => return None,
    };
    Some(packed as i32)
}

fn layer_linetype_for_layer<'a>(
    document: &'a Document,
    layer: Option<&'a document::tables::Layer>,
    viewport: Option<Handle>,
) -> &'a str {
    if viewport.is_some() {
        if let Some(handle) = viewport_override_for_layer(
            document,
            layer,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportLinetypeOverride,
        )
        .and_then(|value| value.as_handle())
        {
            if let Some(line_type) = document
                .line_types
                .iter()
                .find(|line_type| line_type.handle == handle)
            {
                return line_type.name.as_str();
            }
        }
    }
    layer
        .map(|l| l.line_type.as_str())
        .unwrap_or("Continuous")
}

pub fn render_style_for_common_viewport(
    document: &Document,
    common: &document::entities::EntityCommon,
    viewport: Option<Handle>,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    if crate::scene::block_construction::is_construction(common) {
        return crate::scene::block_construction::display_style();
    }
    let layer_name = &common.layer;
    let layer = document.layers.get(layer_name);
    let (entity_color, aci) = {
        let book_color = common
            .color_book_handle
            .filter(|handle| handle.is_valid())
            .and_then(|handle| document.objects.get(&handle))
            .and_then(|object| match object {
                document::objects::ObjectType::BookColor(book) => Some(&book.color),
                _ => None,
            });
        let ec = book_color.unwrap_or(&common.color);
        let viewport_color =
            (book_color.is_none() && *ec == AcadColor::ByLayer && viewport.is_some())
                .then(|| {
                    viewport_override_for_layer(
                        document,
                        layer,
                        viewport,
                        document::objects::KnownXRecordKind::LayerViewportColorOverride,
                    )
                    .and_then(|value| value.as_i32())
                    .map(layer_override_color)
                })
                .flatten();
        let resolved = if *ec == AcadColor::ByLayer {
            viewport_color
                .as_ref()
                .unwrap_or_else(|| layer.map(|l| &l.color).unwrap_or(&AcadColor::WHITE))
        } else {
            ec
        };
        let aci = match resolved {
            AcadColor::Index(i) => *i,
            _ => 0,
        };
        let [r, g, b, _] = tess_util::aci_to_rgba(resolved);
        let transparency = if common.transparency.is_by_layer() {
            let vp_trans = if viewport.is_some() {
                viewport_override_for_layer(
                    document,
                    layer,
                    viewport,
                    document::objects::KnownXRecordKind::LayerViewportAlphaOverride,
                )
                .and_then(|value| value.as_i32())
                .map(|value| document::types::Transparency::from_alpha_value(value as u32))
            } else {
                None
            };
            vp_trans
                .or_else(|| layer.map(|l| l.transparency))
                .unwrap_or(common.transparency)
        } else {
            common.transparency
        };
        let alpha = 1.0 - transparency.as_percent() as f32;
        ([r, g, b, alpha], aci)
    };

    let elt = &common.linetype;
    let lt_name = if elt.is_empty() || elt.eq_ignore_ascii_case("bylayer") {
        layer_linetype_for_layer(document, layer, viewport)
    } else {
        elt.as_str()
    };
    // Effective scale = global LTSCALE × per-entity scale (both default to 1.0).
    let lt_scale = document.header.linetype_scale as f32 * common.linetype_scale as f32;
    let (pattern_length, pattern) = resolve_pattern(&document.line_types, lt_name, lt_scale);

    let line_weight_px = {
        let ew = &common.line_weight;
        let viewport_lineweight = (viewport.is_some() && matches!(ew, LineWeight::ByLayer))
        .then(|| {
            viewport_override_for_layer(
                document,
                layer,
                viewport,
                document::objects::KnownXRecordKind::LayerViewportLineweightOverride,
            )
            .and_then(|value| value.as_i32())
            .map(|value| LineWeight::from_value(value as i16))
        })
        .flatten();
        let resolved = match ew {
            // Default is a width of its own, not the layer's.
            LineWeight::ByLayer | LineWeight::ByBlock => viewport_lineweight
                .as_ref()
                .or_else(|| layer.map(|l| &l.line_weight))
                .unwrap_or(&LineWeight::Default),
            _ => ew,
        };
        lineweight_to_px(resolved)
    };

    (entity_color, pattern_length, pattern, line_weight_px, aci)
}

pub fn render_style_for_viewport(
    document: &Document,
    e: &EntityType,
    viewport: Option<Handle>,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    let mut style = render_style_for_common_viewport(document, e.common(), viewport);
    if has_no_lineweight(e) {
        style.3 = NO_LINEWEIGHT_PX;
    }
    style
}

/// The width of what has no lineweight: the thinnest line there is, one pixel
/// on the screen and a hairline on paper.
const NO_LINEWEIGHT_PX: f32 = 0.0;

/// A point marks a place. Its lineweight property is kept, but the marker is
/// thin whatever it says, as in other CAD programs.
pub(in crate::scene) fn has_no_lineweight(e: &EntityType) -> bool {
    matches!(e, EntityType::Point(_))
}

pub fn has_resolved_book_color_common(
    document: &Document,
    common: &document::entities::EntityCommon,
) -> bool {
    common
        .color_book_handle
        .filter(|handle| handle.is_valid())
        .and_then(|handle| document.objects.get(&handle))
        .is_some_and(|object| matches!(object, document::objects::ObjectType::BookColor(_)))
}

pub fn has_resolved_book_color(document: &Document, e: &EntityType) -> bool {
    has_resolved_book_color_common(document, e.common())
}

/// Resolved render style used as the inheritance source for a block child's
/// ByBlock properties (the INSERT's own style) or its layer-0 properties (the
/// INSERT's *layer* style). Bundled so it threads through the block-expansion
/// call chain as a single value.
#[derive(Clone, Copy, Debug)]
pub struct InheritStyle {
    pub color: [f32; 4],
    pub pat_len: f32,
    pub pat: [f32; 8],
    pub lw_px: f32,
    /// The layer is turned off. A block member on layer 0 shows on the
    /// layer of the reference that places it, so it is hidden with it; the
    /// members on other layers are not.
    pub off: bool,
}

/// An INSERT's dash pattern as its ByBlock children inherit it: the linetype is
/// the INSERT's, but the linetype scale that applies is the child's own.
pub fn insert_pattern_for_children(
    common: &document::entities::EntityCommon,
    pat_len: f32,
    pat: [f32; 8],
) -> (f32, [f32; 8]) {
    let own_scale = common.linetype_scale as f32;
    if !own_scale.is_finite() || own_scale.abs() <= 1.0e-9 {
        return (pat_len, pat);
    }
    (pat_len / own_scale, pat.map(|value| value / own_scale))
}

/// Convert a concrete (already layer-resolved) lineweight to display pixels.
/// Kept below 1 px for thin weights so plots and SVG get the true width;
/// the GPU paths draw at least 1 px (#1749).
pub fn lineweight_to_px(lw: &LineWeight) -> f32 {
    lw.millimeters()
        .map_or_else(
            crate::scene::cache::block_cache::default_lineweight_mm,
            |mm| mm as f32,
        )
        * MM_TO_PX
}

/// Resolve a layer's own color / linetype / lineweight to concrete render
/// values — what a fully-ByLayer entity on that layer would draw as. Used for
/// the layer-0 block rule: a block child on layer "0" inherits the block
/// reference's layer through this. Color is returned RAW (background adaptation
/// happens at emit time). Falls back to white / Continuous / the default
/// lineweight when the layer is missing.
pub fn layer_render_style(document: &Document, layer_name: &str) -> InheritStyle {
    layer_render_style_viewport(document, layer_name, None)
}

pub fn layer_render_style_viewport(
    document: &Document,
    layer_name: &str,
    viewport: Option<Handle>,
) -> InheritStyle {
    let layer = document.layers.get(layer_name);
    let has_vp = viewport.is_some();
    let viewport_color = if has_vp {
        viewport_override(
            document,
            layer_name,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportColorOverride,
        )
        .and_then(|value| value.as_i32())
        .map(layer_override_color)
    } else {
        None
    };
    let color = viewport_color
        .as_ref()
        .or_else(|| layer.map(|layer| &layer.color))
        .unwrap_or(&AcadColor::WHITE);
    let [r, g, b, _] = tess_util::aci_to_rgba(color);
    let alpha = if has_vp {
        viewport_override(
            document,
            layer_name,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportAlphaOverride,
        )
        .and_then(|value| value.as_i32())
        .map(|value| document::types::Transparency::from_alpha_value(value as u32))
        .or_else(|| layer.map(|layer| layer.transparency))
        .map(|transparency| 1.0 - transparency.as_percent() as f32)
        .unwrap_or(1.0)
    } else {
        layer
            .map(|layer| layer.transparency)
            .map(|transparency| 1.0 - transparency.as_percent() as f32)
            .unwrap_or(1.0)
    };
    let lt_name = if has_vp {
        viewport_override(
            document,
            layer_name,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportLinetypeOverride,
        )
        .and_then(|value| value.as_handle())
        .and_then(|handle| {
            document
                .line_types
                .iter()
                .find(|line_type| line_type.handle == handle)
        })
        .map(|line_type| line_type.name.as_str())
        .or_else(|| layer.map(|layer| layer.line_type.as_str()))
        .unwrap_or("Continuous")
    } else {
        layer
            .map(|layer| layer.line_type.as_str())
            .unwrap_or("Continuous")
    };
    let lt_scale = document.header.linetype_scale as f32;
    let (pat_len, pat) = resolve_pattern(&document.line_types, lt_name, lt_scale);
    let viewport_lineweight = if has_vp {
        viewport_override(
            document,
            layer_name,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportLineweightOverride,
        )
        .and_then(|value| value.as_i32())
        .map(|value| LineWeight::from_value(value as i16))
    } else {
        None
    };
    let lw = viewport_lineweight
        .as_ref()
        .or_else(|| layer.map(|layer| &layer.line_weight))
        .unwrap_or(&LineWeight::Default);
    InheritStyle {
        color: [r, g, b, alpha],
        pat_len,
        pat,
        lw_px: lineweight_to_px(lw),
        off: layer.is_some_and(|layer| layer.flags.off),
    }
}

pub use crate::entities::block_ref::is_effective_layer_zero;

/// Like `render_style_for` but resolves a block sub-entity's inherited
/// properties: ByBlock inherits the INSERT's style, and (the layer-0 rule) a
/// sub-entity on layer "0" with ByLayer properties inherits the INSERT's
/// *layer* style (`l0`). Explicit properties always win. Call this for
/// exploded block sub-entities so color/linetype/lineweight propagate right.
pub fn render_style_for_block_sub(
    document: &Document,
    e: &EntityType,
    insert_color: [f32; 4],
    insert_pat_len: f32,
    insert_pat: [f32; 8],
    insert_lw_px: f32,
    l0: InheritStyle,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    render_style_for_block_sub_viewport(
        document,
        e,
        insert_color,
        insert_pat_len,
        insert_pat,
        insert_lw_px,
        l0,
        None,
    )
}

pub fn render_style_for_block_sub_viewport(
    document: &Document,
    e: &EntityType,
    insert_color: [f32; 4],
    insert_pat_len: f32,
    insert_pat: [f32; 8],
    insert_lw_px: f32,
    l0: InheritStyle,
    viewport: Option<Handle>,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    let (color, pat_len, pat, lw_px, aci) = render_style_for_viewport(document, e, viewport);
    let common = e.common();
    let on_l0 = is_effective_layer_zero(&common.layer);

    let has_book_color = has_resolved_book_color(document, e);
    let resolved_rgb = if !has_book_color && common.color == AcadColor::ByBlock {
        insert_color
    } else if !has_book_color && on_l0 && common.color == AcadColor::ByLayer {
        l0.color
    } else {
        color
    };
    let alpha = if common.transparency.is_by_block() {
        insert_color[3]
    } else if on_l0 && common.transparency.is_by_layer() {
        l0.color[3]
    } else {
        color[3]
    };
    let final_color = [resolved_rgb[0], resolved_rgb[1], resolved_rgb[2], alpha];

    let lt_bylayer = common.linetype.is_empty() || common.linetype.eq_ignore_ascii_case("bylayer");
    let (final_pat_len, final_pat) = if common.linetype.eq_ignore_ascii_case("byblock") {
        (insert_pat_len, insert_pat)
    } else if on_l0 && lt_bylayer {
        (l0.pat_len, l0.pat)
    } else {
        (pat_len, pat)
    };

    let final_lw = if has_no_lineweight(e) {
        NO_LINEWEIGHT_PX
    } else if matches!(common.line_weight, LineWeight::ByBlock) {
        insert_lw_px
    } else if on_l0 && matches!(common.line_weight, LineWeight::ByLayer) {
        l0.lw_px
    } else {
        lw_px
    };

    (final_color, final_pat_len, final_pat, final_lw, aci)
}

/// How far `color`, drawn for colour index `aci`, was faded toward
/// `background` (a locked layer, a reference, REFEDIT): the share of the way
/// from the index's screen colour, the same on every channel the way moves.
/// `None` for the index's own colour, or for a colour off that way.
fn index_fade_share(color: [f32; 4], aci: u8, background: [f32; 4]) -> Option<f32> {
    let [r, g, b] = crate::display::screen_palette::screen_rgb(aci);
    let own = [r, g, b, color[3]];
    [own, adapt_to_bg(own, background)].into_iter().find_map(|base| {
        let mut share: Option<f32> = None;
        for channel in 0..3 {
            let way = background[channel] - base[channel];
            let moved = color[channel] - base[channel];
            if way.abs() < 0.05 {
                if moved.abs() > 0.01 {
                    return None;
                }
                continue;
            }
            let along = moved / way;
            match share {
                Some(known) if (known - along).abs() > 0.01 => return None,
                Some(_) => {}
                None => share = Some(along),
            }
        }
        share.filter(|share| *share > 0.01 && *share < 0.99)
    })
}

/// Adapt white→black or black→white based on background luminance.
/// White entities on light backgrounds become black, black entities on dark
/// backgrounds become white. An index's marked screen colour takes its colour
/// for the background (`screen_palette`): a light sheet darkens the greys.
/// All other colors pass through unchanged.
pub fn adapt_to_bg(color: [f32; 4], bg: [f32; 4]) -> [f32; 4] {
    let lum = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
    // Only exact white / black swap: that is colour 7 (and interface colours).
    // Authored colours reach here nudged off both, so they stay as drawn —
    // a true-colour white mask on a light sheet remains white. (#1500)
    let is_white = color[..3] == [1.0; 3];
    let is_black = color[..3] == [0.0; 3];
    if is_white && lum > 0.5 {
        [0.0, 0.0, 0.0, color[3]]
    } else if is_black && lum <= 0.5 {
        [1.0, 1.0, 1.0, color[3]]
    } else if let Some([r, g, b]) =
        crate::display::screen_palette::for_background([color[0], color[1], color[2]], lum > 0.5)
            .or_else(|| crate::display::screen_palette::index_250_for([color[0], color[1], color[2]], lum))
    {
        [r, g, b, color[3]]
    } else {
        color
    }
}

/// What the shaders' `resolve_bg` does, on the CPU: for wires taken from a
/// set that may have been built under another background (sets are shared
/// across backgrounds, `Scene::sets_follow_background`) and leave the GPU,
/// a plot among them.
pub fn resolve_rules_for_bg(wires: &mut [WireModel], bg: [f32; 4]) {
    for wire in wires {
        let (_, rule) = crate::scene::pipeline::wire_gpu::bg_rule_of(wire, wire.color);
        if rule == 2.0 {
            wire.color = bg;
        } else if crate::scene::pipeline::wire_gpu::rule_adapts(rule) {
            let raw = wire.bg_adapt.as_deref().map_or(wire.color, |adapt| adapt.raw_color);
            wire.color = adapt_to_bg(raw, bg);
        }
        if wire.text_verts.is_empty() {
            continue;
        }
        let rules: Vec<([f32; 4], f32)> = wire
            .text_verts
            .iter()
            .enumerate()
            .map(|(index, vertex)| crate::scene::pipeline::wire_gpu::text_bg_rule_of(wire, index, vertex.color))
            .collect();
        if rules.iter().all(|(_, rule)| *rule == 0.0) {
            continue;
        }
        let geom = std::sync::Arc::make_mut(&mut wire.geom);
        for (vertex, (raw, rule)) in geom.text_verts.iter_mut().zip(rules) {
            if crate::scene::pipeline::wire_gpu::rule_adapts(rule) {
                vertex.color = adapt_to_bg(raw, bg);
            }
        }
    }
}

/// Re-resolve display colours for `bg`, for wires that recorded what their
/// resolution consumed.
///
/// This is what lets a set tessellated under one background be shown under
/// another without rebuilding it: the geometry never depended on the
/// background, only the colours did — see the `let _ = bg_color;` in
/// `block_cache::local_wires_for`.
///
/// Every colour is recomputed from `raw_color`, never from the current
/// `color`, so the pass is idempotent and safe over a set that mixes memoized
/// wires with freshly tessellated ones. Recomputing from `color` would not be:
/// `adapt_to_bg` maps a near-white colour to pure black, and pure black back
/// to pure *white*, so a second application loses the original tint.
///
/// Wires with `bg_adapt: None` — everything not built by `Batches::finalize` —
/// are left alone.
pub fn resolve_colors_for_bg(wires: &mut [WireModel], bg: [f32; 4]) {
    for wire in wires {
        let Some(adapt) = wire.bg_adapt.as_deref() else {
            continue;
        };
        let contrast = adapt.contrast_bg.unwrap_or(bg);
        wire.color = if adapt.canvas_color {
            bg
        } else if adapt.preserve_color {
            adapt.raw_color
        } else {
            adapt_to_bg(adapt.raw_color, contrast)
        };
        if !adapt.preserve_color && !wire.text_verts.is_empty() {
            let geom = std::sync::Arc::make_mut(&mut wire.geom);
            for (vertex, raw) in geom.text_verts.iter_mut().zip(&adapt.text_raw_colors) {
                vertex.color = adapt_to_bg(*raw, contrast);
            }
        }
    }
}

// ── Primitive builder helpers (called by ViewportPane's shader::Program impl) ──

impl Scene {
    /// Gather the SDF glyph quads carried on a viewport's wire set into one
    /// flat vertex list for the text render pass. The tessellator attaches the
    /// quads to each entity's own wire (and the block-expand loop transforms
    /// block-instance quads to world), so gathering is a cheap walk. Cached on
    /// `wire_content_id` — the wire-buffer content id — so an unchanged wire
    /// set (pan / zoom) is walked once, not every frame; the id changes when
    /// geometry or selection rebuilds the wires, re-tinting selected glyphs.
    /// Empty when SDF text is disabled.
    pub(in crate::scene) fn gather_text_verts(
        &self,
        wires: &[WireModel],
        wire_content_id: u64,
        source_key: u64,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> std::sync::Arc<TextSet> {
        self.gather_shown_text_verts(wires, wire_content_id, source_key, None, depth_map)
    }

    /// The text sets a frame gathers: the shared base's, those of the views
    /// freezing layers and each view's overlay, kept for every viewport of the
    /// frame. Emptied midway, a view gathered its set again, and the copy was
    /// uploaded apart from the one the views before it share.
    fn text_cache_limit(&self) -> usize {
        (2 * self.frame_wire_set_count() + 2).max(8)
    }

    /// [`Self::gather_text_verts`] without the glyphs of the `hidden`
    /// objects (keyed apart by the caller).
    pub(in crate::scene) fn gather_shown_text_verts(
        &self,
        wires: &[WireModel],
        wire_content_id: u64,
        source_key: u64,
        hidden: Option<&rustc_hash::FxHashSet<Handle>>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> std::sync::Arc<TextSet> {
        use std::sync::Arc;
        let limit = self.text_cache_limit();
        // The glyphs bake draw depths: with every depth assigned anew
        // (HATCHTOBACK) the same wires draw other glyphs.
        let depths = self.draw_depth_generation();
        let wire_content_id = wire_content_id ^ depths.rotate_left(40);
        let remember_content = |vertices: &Arc<TextSet>| {
            let mut cache = self.memos.sdf_text_cache.borrow_mut();
            // Both newly gathered and reused vertices create a content key.
            if cache.len() >= limit {
                cache.clear();
            }
            cache.insert(wire_content_id, Arc::clone(vertices));
        };
        {
            let cache = self.memos.sdf_text_cache.borrow();
            if let Some(verts) = cache.get(&wire_content_id) {
                return verts.clone();
            }
        }
        // A new content id (every geometry edit) misses the cache — but if no
        // text-bearing entity changed since the last build, the glyphs are
        // identical, so reuse them instead of re-walking every wire. Reuse is
        // per `source_key`: another source's glyphs are a different wire set,
        // not an older build of this one (#403). The glyphs also bake the
        // entity draw-order depth (below), which shifts whenever an entity is
        // added or removed — reuse only across rank-stable (all-Modified)
        // edits.
        {
            let reuse = {
                let last = self.tessellation.last_sdf_text.borrow();
                match last.get(&source_key) {
                    Some((epoch, held_depths, arc))
                        if *held_depths == depths
                            && self.text_unchanged(*epoch)
                            && self.draw_ranks_stable(*epoch) =>
                    {
                        Some(arc.clone())
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                remember_content(&arc);
                self.tessellation.last_sdf_text
                    .borrow_mut()
                    .insert(source_key, (self.epochs.geometry_epoch, depths, arc.clone()));
                return arc;
            }
        }
        // Only the chunks whose wires changed are gathered again. Most wires
        // carry no text, but finding the ones that do touches every wire, so
        // the walk runs across the cores.
        let previous = self.tessellation.last_sdf_text.borrow().get(&source_key).map(|(_, _, set)| Arc::clone(set));
        let verts = TextSet::gather(wires, hidden, depth_map, previous.as_ref());
        remember_content(&verts);
        {
            let mut last = self.tessellation.last_sdf_text.borrow_mut();
            if last.len() > limit {
                last.clear();
            }
            last.insert(source_key, (self.epochs.geometry_epoch, depths, verts.clone()));
        }
        verts
    }

    pub(in crate::scene) fn annotation_context_highlight_wires(
        &self,
        inst: &ViewportInstance,
        selected_part: bool,
    ) -> Arc<Vec<WireModel>> {
        self.annotation_context_highlight_parts(inst, selected_part).0
    }

    /// The annotation highlight of the selected (`selected_part`) or the
    /// hovered objects, and the other scale representations of the selected
    /// annotative objects (SELECTIONANNODISPLAY). Those are drawn as they
    /// are, dimmed by XFADECTL, never into the highlight halo.
    pub(in crate::scene) fn annotation_context_highlight_parts(
        &self,
        inst: &ViewportInstance,
        selected_part: bool,
    ) -> (Arc<Vec<WireModel>>, Arc<Vec<WireModel>>) {
        if self.session.selection_set.selected.is_empty()
            && self.highlights.hover_highlight.is_none()
            && self.highlights.constraint_hover_highlights.is_empty()
            && self.highlights.box_hover_highlights.is_empty()
        {
            return (Arc::new(Vec::new()), Arc::new(Vec::new()));
        }

        let content_viewport =
            !inst.paper_sheet && inst.tile_idx.is_none() && inst.handle != Handle::NULL;
        let target_block = if inst.paper_sheet {
            self.current_layout_block_handle()
        } else {
            self.content_render_block_handle()
        };
        let annotation_scale_handle = if inst.paper_sheet {
            self.session.paper_annotation_scale_handle()
        } else if content_viewport {
            self.viewport_scale_handle(inst.handle)
        } else {
            crate::scene::annotative::scale_handle_by_name(
                &self.session.document,
                &self.session.document.header.current_annotation_scale,
            )
        };
        let annotation_scale = if inst.paper_sheet {
            1.0
        } else if content_viewport {
            // viewport_annotation_multiplier's lookup, reusing the handle
            // resolved above instead of rescanning the scale objects again.
            annotation_scale_handle
                .and_then(|handle| match self.session.document.objects.get(&handle) {
                    Some(document::objects::ObjectType::Scale(scale)) => {
                        Some(scale.inverse_factor() as f32)
                    }
                    _ => None,
                })
                .unwrap_or(self.display_settings.annotation_scale)
        } else {
            self.display_settings.annotation_scale
        };
        // Frozen layers as a borrowed slice: the signature fold below reads
        // it directly; the HashSet is built only after a cache miss.
        let frozen_layers: &[Handle] = if content_viewport {
            match self.session.document.get_entity(inst.handle) {
                Some(EntityType::Viewport(viewport)) => &viewport.frozen_layers,
                _ => &[],
            }
        } else {
            &[]
        };
        let bg = self.current_bg();
        let all_visible = self.annotation_all_visible();
        // The outline of a solid is built for the size its edges show at, so
        // in a drawing that has solids the wires follow the steps of this
        // view's scale. A perspective view shows an edge at more than one
        // size and outlines the solids in full.
        let interaction_meshes = self.interaction_meshes_arc();
        let outline_step = (!interaction_meshes.is_empty()
            && inst.camera.projection == crate::scene::view::camera::Projection::Orthographic)
            .then(|| {
                crate::scene::outline_detail::step(
                    (inst.screen_rect.height * 0.5 / inst.camera.ortho_size() * device_scale())
                        as f64,
                )
            })
            .flatten();
        // While the view is being zoomed the outlines stay the ones it had:
        // they are built again once it rests, not at every step it crosses.
        let outline_step = {
            let mut steps = self.tessellation.outline_steps.borrow_mut();
            let view = (inst.handle, inst.tile_idx);
            match (outline_step, steps.get(&view)) {
                (Some(_), Some(kept)) if self.navigating_lod() => *kept,
                _ => {
                    steps.insert(view, outline_step);
                    outline_step
                }
            }
        };

        let mut key = 0xcbf2_9ce4_8422_2325_u64;
        let mut mix =
            |value: u64| key = key.rotate_left(17) ^ value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        mix(self.epochs.geometry_epoch);
        mix(outline_step.map_or(u64::MAX, |step| step as u32 as u64));
        if !selected_part {
            // The hover part is `hovered − selected`: it changes on a rollover
            // or marquee tick (hover_generation) and on a selection change.
            mix(self.session.selection_set.selection_generation);
            mix(self.highlights.hover_generation);
        }
        mix(target_block.value());
        mix(annotation_scale_handle.map_or(0, |handle| handle.value()));
        mix(annotation_scale.to_bits() as u64);
        mix(u64::from(content_viewport));
        mix(u64::from(all_visible));
        mix(self.display_settings.selection_anno_display as u64);
        mix(self.display_settings.display_options.refedit as u64);
        mix(self.session.active_viewport.map_or(0, |handle| handle.value()));
        mix(crate::scene::text::sdf_atlas::generation());
        for component in bg.into_iter().chain(self.display_settings.selection_color) {
            mix(component.to_bits() as u64);
        }
        // Wrapping-add of a bijective mix per handle: duplicates in the
        // slice add rather than cancel in XOR pairs, and equal-sum handle
        // sets do not collapse. Same slice hashes alike; a duplicate only
        // costs a cache miss.
        let mut frozen_sig = frozen_layers.len() as u64;
        for handle in frozen_layers {
            let x = (handle.value() ^ (handle.value() >> 32)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            frozen_sig = frozen_sig.wrapping_add(x ^ (x >> 16));
        }
        mix(frozen_sig);

        if selected_part {
            if let Some((selected, segments, parts, wires, alternates)) =
                self.caches.annotation_selected_cache.borrow().get(&key)
            {
                if selected == &self.session.selection_set.selected
                    && segments == &self.session.selection_set.sub_segments
                    && parts == &self.session.selection_set.sub_parts
                {
                    return (Arc::clone(wires), Arc::clone(alternates));
                }
            }
        } else if let Some(wires) = self.caches.annotation_highlight_cache.borrow().get(&key) {
            return (Arc::clone(wires), Arc::new(Vec::new()));
        }

        let mut highlighted: Vec<(Handle, bool)> = if selected_part {
            self.session.selection_set.selected.iter().copied().map(|handle| (handle, true)).collect()
        } else {
            self.hover_highlight_handles()
                .into_iter()
                .filter(|handle| !self.session.selection_set.selected.contains(handle))
                .map(|handle| (handle, false))
                .collect()
        };
        highlighted.sort_unstable_by_key(|(handle, _)| handle.value());
        // Cache miss: materialize the frozen set the visibility walk needs.
        let frozen: rustc_hash::FxHashSet<Handle> = frozen_layers.iter().copied().collect();

        let empty_selection = rustc_hash::FxHashSet::default();
        // Avoid rescanning every mesh for every highlighted entity. A large
        // cumulative selection contains mostly non-mesh entities, so index
        // the comparatively small mesh set once for this rebuild.
        let mut meshes_by_handle = rustc_hash::FxHashMap::<Handle, Vec<_>>::default();
        for mesh in interaction_meshes.iter() {
            if let Some(handle) = mesh.entity_handle() {
                meshes_by_handle.entry(handle).or_default().push(mesh.as_ref());
            }
        }
        let mut wires = Vec::new();
        let mut alternates = Vec::new();
        let mut edge_prototypes = rustc_hash::FxHashMap::default();
        let mut outline_detail = OutlineDetail::new(outline_step);
        for (handle, selected) in highlighted {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            if !self.resident_entity_visible(
                entity,
                target_block,
                Some(&frozen),
                annotation_scale_handle,
                true,
            ) {
                continue;
            }

            let tint = if selected {
                opaque(self.display_settings.selection_color)
            } else {
                WireModel::hover()
            };
            if let Some(points) = selected
                .then(|| self.picked_segment_points(handle).or_else(|| self.picked_part_points(handle)))
                .flatten()
            {
                // Only vertices picked: they show as marks.
                if !points.is_empty() {
                    wires.push(WireModel::solid_f64(
                        handle.value().to_string(),
                        points,
                        tint,
                        true,
                    ));
                }
                continue;
            }
            for set in meshes_by_handle.get(&handle).into_iter().flatten() {
                let name = format!("{}{}", crate::scene::pipeline::MESH_EDGE_PREFIX, handle.value());
                let level = outline_detail.step_of(set);
                if let Some(stub) = moved_edge_outline(
                    set,
                    &mut edge_prototypes,
                    &mut outline_detail,
                    level,
                    &name,
                    tint,
                    selected,
                ) {
                    wires.push(stub);
                    continue;
                }
                let (edges, _) = set.outline_edges();
                if edges.len() < 2 {
                    continue;
                }
                let points = placed_edge_points(
                    &outline_detail.edges(set, level),
                    set.instance_transform.as_ref(),
                );
                wires.push(edge_outline(name, points, tint, selected));
            }

            if matches!(entity, EntityType::Hatch(_)) {
                if selected {
                    if let Some(mut wire) = self.hatch_outline_wire(handle) {
                        let (_, pattern_length, pattern, line_weight_px, aci) =
                            render_style_for_viewport(
                                &self.session.document,
                                entity,
                                content_viewport.then_some(inst.handle),
                            );
                        wire.color = opaque(self.display_settings.selection_color);
                        wire.selected = true;
                        wire.set_dash_pattern(pattern_length, pattern);
                        wire.line_weight_px = line_weight_px;
                        wire.aci = aci;
                        wires.push(wire);
                    }
                }
                continue;
            }

            // The face pass draws a 3D face: no line of the set the highlight
            // searches carries it, so its visible edges are added here.
            if let EntityType::Face3D(face) = entity {
                let points = face3d_edge_points(face);
                if points.len() >= 2 {
                    let (_, pattern_length, pattern, line_weight_px, aci) =
                        render_style_for_viewport(
                            &self.session.document,
                            entity,
                            content_viewport.then_some(inst.handle),
                        );
                    let mut wire = WireModel::solid_f64_named(
                        crate::display::wire_model::WireName::from_handle(handle),
                        points,
                        tint,
                        selected,
                    );
                    wire.set_dash_pattern(pattern_length, pattern);
                    wire.line_weight_px = line_weight_px;
                    wire.aci = aci;
                    wires.push(wire);
                }
                continue;
            }

            // SELECTIONANNODISPLAY: a selected annotative object shows its
            // other scale representations; a hovered one does not.
            if !selected
                || self.display_settings.selection_anno_display == 0
                || !crate::scene::annotative::is_annotative(&self.session.document, entity)
            {
                continue;
            }

            let mut scales: Vec<Handle> =
                crate::scene::annotative::object_scale_memberships(&self.session.document, handle)
                    .into_iter()
                    .map(|(_, scale)| scale)
                    .collect();
            scales.sort_unstable_by_key(Handle::value);
            scales.dedup();

            let base_visible = !crate::scene::annotative::annotative_offscale_for(
                &self.session.document,
                entity.common(),
                annotation_scale_handle,
                all_visible,
            );
            let displayed_scale = base_visible
                .then(|| {
                    crate::scene::annotative::active_object_context_for_scale(
                        &self.session.document,
                        handle,
                        annotation_scale_handle,
                    )
                    .map(|context| context.scale)
                })
                .flatten();
            for scale in scales {
                if displayed_scale == Some(scale) {
                    continue;
                }
                let context_scale = match self.session.document.objects.get(&scale) {
                    Some(document::objects::ObjectType::Scale(value)) => {
                        value.inverse_factor() as f32
                    }
                    _ => annotation_scale,
                };
                let block_cache = self.block_cache_arc_for(Some(scale), true, self.session.active_viewport);
                let mut context_wires = crate::scene::tessellate_entity(
                    &self.session.document,
                    &empty_selection,
                    self.session.active_viewport,
                    bg,
                    context_scale,
                    Some(scale),
                    entity,
                    Some(&block_cache),
                    None,
                    None,
                    content_viewport.then_some(1.0),
                    self.session.visibility.reference_only.handles(),
                    self.display_settings.display_options,
                );
                // Dimmed: the selection colour faded toward the background
                // by XFADECTL, without a highlight or halo of its own.
                let dim = crate::scene::cache::block_cache::refedit_fade(
                    tint,
                    bg,
                    self.display_settings.display_options,
                );
                for wire in &mut context_wires {
                    wire.color = dim;
                    wire.selected = false;
                    for vertex in &mut wire.text_verts {
                        vertex.color = [dim[0], dim[1], dim[2], vertex.color[3]];
                    }
                }
                alternates.extend(context_wires);
            }
        }

        let wires = Arc::new(wires);
        let alternates = Arc::new(alternates);
        if selected_part {
            let mut cache = self.caches.annotation_selected_cache.borrow_mut();
            if cache.len() > 16 {
                cache.clear();
            }
            cache.insert(
                key,
                (
                    self.session.selection_set.selected.clone(),
                    self.session.selection_set.sub_segments.clone(),
                    self.session.selection_set.sub_parts.clone(),
                    Arc::clone(&wires),
                    Arc::clone(&alternates),
                ),
            );
        } else {
            let mut cache = self.caches.annotation_highlight_cache.borrow_mut();
            if cache.len() > 16 {
                cache.clear();
            }
            cache.insert(key, Arc::clone(&wires));
        }
        (wires, alternates)
    }

    /// Build the unified multi-viewport `Primitive` for the current layout.
    /// Model layout → one full-window viewport (more once tiled); paper
    /// layout → one viewport per floating content viewport. Each entry is
    /// rendered into its own screen rectangle by its own inner pipeline.
    pub fn build_viewports(
        &self,
        bounds: Rectangle,
        model_render_mode: document::entities::ViewportRenderMode,
        _hover_region: Option<usize>,
        show_viewcube: bool,
        show_interaction: bool,
        viewcube_text_color: [f32; 4],
    ) -> Primitive {
        let nav_build_started = iced::time::Instant::now();
        let perf_nav = self.take_nav_perf();
        // Hover comes from the scene cell driven by the app-level
        // `CursorMoved` handler — the cube overlay sits above the shader
        // and would otherwise mask the move event from `Program::update`.
        let hover_region = show_interaction
            .then(|| self.view_state.viewcube_hover.get())
            .flatten();
        self.selection.borrow_mut().view.vp_size = (bounds.width, bounds.height);
        if bounds.height > 0.0 {
            self.set_render_aspect(bounds.width / bounds.height);
            self.set_render_pixel_scale(bounds.width, bounds.height);
        }
        let canvas = (bounds.width.max(1.0), bounds.height.max(1.0));
        let mut instances = self.active_viewports(canvas.0, canvas.1, model_render_mode);
        let views_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
        self.push_sheet_over(&mut instances, show_interaction, true);
        let split_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
        // Transparent clear — outside drawn geometry the resolve texture
        // stays at alpha=0, so the alpha-blended blit reveals the container
        // background (model bg, or the desk colour in a paper layout).
        let bg_color = [0.0, 0.0, 0.0, 0.0];
        // A content viewport left out has less than a pixel on the canvas:
        // `viewport_screen_rect` never makes one smaller than that.
        let mut off_canvas = Vec::new();
        let viewports: Vec<ViewportData> = instances
            .iter()
            .filter_map(|inst| {
                let force = self.refresh_consume(self.instance_id_for(inst));
                let data = self.viewport_data_for(
                    inst,
                    canvas,
                    hover_region,
                    show_viewcube,
                    show_interaction,
                    force,
                );
                if data.is_none() && inst.tile_idx.is_none() && !inst.paper_sheet {
                    off_canvas.push(self.render_instance_id(inst));
                }
                data
            })
            .collect();
        let built_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
        if built_ms >= 1.0 {
            crate::perf_record!(
                "[perf] views-build total={built_ms:.1}ms views={views_ms:.1} sheet-split={:.1} data={:.1} viewports={}",
                split_ms - views_ms,
                built_ms - split_ms,
                viewports.len(),
            );
        }
        // Empty viewports → blit nothing; the container background (model bg
        // or the paper desk colour) stays visible.
        let perf_nav = perf_nav.map(|mut sample| {
            sample.build_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
            sample
        });
        Primitive {
            scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
            geometry_epoch: self.epochs.geometry_epoch,
            display_scale: Some(std::sync::Arc::clone(&self.view_state.last_display_scale)),
            viewports,
            bg_color,
            viewcube_text_color,
            selection_color: self.display_settings.selection_color,
            selection_effect: true,
            selection_glow: self.display_settings.selection_effect,
            selection_widen: self.display_settings.selection_widen,
            selection_halo: self.display_settings.selection_halo,
            nav_perf: perf_nav,
            off_canvas,
            layer_pick: self.take_layer_pick_source(),
        }
    }

    /// What `build` makes of a view, for a picture off the screen. Nothing draws
    /// it again when the points come that its views ask for, and a plot draws a
    /// view in parts that have to match.
    #[cfg(not(target_arch = "wasm32"))]
    fn for_a_picture<T>(&self, build: impl Fn() -> T) -> T {
        use crate::scene::model::point_cloud::detail;
        let before = detail::arrivals();
        self.view_state.picture.set(true);
        let mut made = build();
        if detail::settle() != before {
            made = build();
        }
        self.view_state.picture.set(false);
        made
    }

    /// Build a headless off-screen [`Primitive`] for the active layout without
    /// mutating `vp_size`, render aspect, nav-perf, or live selection state.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn build_offscreen_primitive(
        &self,
        bounds: Rectangle,
        model_render_mode: document::entities::ViewportRenderMode,
        highlight_handles: Option<&rustc_hash::FxHashSet<document::Handle>>,
        paper_space_last: bool,
    ) -> Primitive {
        let canvas = (bounds.width.max(1.0), bounds.height.max(1.0));
        let instances = if self.session.current_layout == "Model" {
            let tiles = self.view_state.model_tiles.borrow();
            let active = self
                .view_state.active_model_tile
                .get()
                .min(tiles.len().saturating_sub(1));
            vec![ViewportInstance {
                handle: Handle::NULL,
                tile_idx: (!tiles.is_empty()).then_some(active),
                screen_rect: Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: canvas.0,
                    height: canvas.1,
                },
                camera: self.view_state.camera.borrow().clone(),
                render_mode: model_render_mode,
                active: true,
                grid_on: false,
                spacing: crate::scene::ViewSpacing::default(),
                paper_sheet: false,
                sheet_over: false,
            }]
        } else {
            let mut instances = self.active_viewports(canvas.0, canvas.1, model_render_mode);
            // Plotting paper space last draws the whole sheet over the
            // viewports below; no draw-order split then.
            self.push_sheet_over(&mut instances, false, !paper_space_last);
            instances
        };

        let mut viewports: Vec<ViewportData> = self.for_a_picture(|| {
            instances
                .iter()
                .filter_map(|inst| self.viewport_data_for(inst, canvas, None, false, false, true))
                .collect()
        });

        // Retain strong Arcs so async background GPU preparation never loses Weak targets.
        for vp in &mut viewports {
            vp.skip_hatch = false;
            vp.force_rasterize = true;
            if vp._wires_copy.is_none() {
                if let Some(wires) = vp.wires.upgrade() {
                    vp._wires_copy = Some(wires);
                }
            }
            if vp._draw_depths_copy.is_none() {
                if let Some(depths) = vp.draw_depths.upgrade() {
                    vp._draw_depths_copy = Some(depths);
                }
            }
        }

        // Paper space sheet adjustments: strip `paper_printable_area` guide and
        // optionally split the sheet into background fill (first) + content
        // viewports + paper overlay entities (last, matching `draw_viewports_first`).
        if self.session.current_layout != "Model" && !viewports.is_empty() {
            if let Some(wires) = viewports[0]._wires_copy.as_mut() {
                if wires.iter().any(|w| w.name == "paper_printable_area") {
                    Arc::make_mut(wires).retain(|w| w.name != "paper_printable_area");
                    viewports[0].wires = Arc::downgrade(wires);
                    viewports[0].wire_content_id = viewports[0]
                        .wire_content_id
                        .wrapping_mul(31)
                        .wrapping_add(1);
                }
            }

            if paper_space_last && viewports.len() > 1 {
                let sheet = viewports.remove(0);
                let mut bg_sheet = sheet.clone();
                bg_sheet.drop_objects();
                let bg_hatches: Vec<_> = sheet
                    .hatches
                    .iter()
                    .filter(|h| h.draw_depth <= -1.5)
                    .cloned()
                    .collect();
                bg_sheet.hatches = Arc::new(bg_hatches);
                bg_sheet.skip_background = false;

                let mut overlay_sheet = sheet;
                overlay_sheet.instance_id ^= 0x5053_4f56_4552_4c41;
                overlay_sheet.skip_background = true;
                if overlay_sheet.hatches.iter().any(|h| h.draw_depth <= -1.5) {
                    Arc::make_mut(&mut overlay_sheet.hatches).retain(|h| h.draw_depth > -1.5);
                }

                let mut reordered = Vec::with_capacity(viewports.len() + 2);
                reordered.push(bg_sheet);
                reordered.extend(viewports);
                reordered.push(overlay_sheet);
                viewports = reordered;
            }
        }

        let hl_color = [0.0, 0.72, 1.0, 1.0];
        let mut selection_effect = false;
        let mut selection_color = self.display_settings.selection_color;
        if let Some(hl) = highlight_handles.filter(|s| !s.is_empty()) {
            let mut sig: u64 = 0xcbf29ce484222325;
            let mut sorted: Vec<u64> = hl.iter().map(|h| h.value()).collect();
            sorted.sort_unstable();
            for val in sorted {
                sig ^= val;
                sig = sig.wrapping_mul(0x100000001b3);
            }
            let hl_arc = Arc::new(hl.clone());
            selection_effect = true;
            selection_color = hl_color;
            for vp in &mut viewports {
                vp.selected_handles = Arc::clone(&hl_arc);
                vp.selection_generation = sig.max(1);
                vp.selected_sig = sig.max(1);

                if vp
                    .hatches
                    .iter()
                    .any(|h| h.entity.is_some_and(|e| hl.contains(&e)))
                {
                    for hatch in Arc::make_mut(&mut vp.hatches).iter_mut() {
                        if hatch.entity.is_some_and(|e| hl.contains(&e)) {
                            hatch.color = hl_color;
                            hatch.aci = 0;
                            hatch.line_weight_px = hatch.line_weight_px.max(2.5);
                            if let crate::scene::model::hatch_model::HatchPattern::Gradient {
                                color2,
                                ..
                            } = &mut hatch.pattern
                            {
                                *color2 = hl_color;
                            }
                        }
                    }
                }

                // Highlighted wipeouts may lack a wire border when WIPEOUTFRAME=0;
                // add a cyan perimeter wire so they light up cleanly on GPU too.
                if vp
                    .wipeout_hatches
                    .iter()
                    .any(|w| w.entity.is_some_and(|e| hl.contains(&e)))
                {
                    let mut extra = Vec::new();
                    for wipeout in vp.wipeout_hatches.iter() {
                        if wipeout.entity.is_some_and(|e| hl.contains(&e))
                            && wipeout.boundary.len() >= 2
                        {
                            let ox = wipeout.world_origin[0];
                            let oy = wipeout.world_origin[1];
                            let mut points: Vec<[f64; 3]> = wipeout
                                .boundary
                                .iter()
                                .map(|&[bx, by]| [ox + f64::from(bx), oy + f64::from(by), 0.0])
                                .collect();
                            if points.first() != points.last() {
                                if let Some(&first) = points.first() {
                                    points.push(first);
                                }
                            }
                            let mut wire = WireModel::solid_f64(
                                format!("{}", wipeout.entity.unwrap_or(Handle::NULL).value()),
                                points,
                                hl_color,
                                false,
                            );
                            wire.line_weight_px = 2.5;
                            extra.push(wire);
                        }
                    }
                    if !extra.is_empty() {
                        if let Some(wires) = vp._wires_copy.as_mut() {
                            Arc::make_mut(wires).extend(extra);
                            vp.wires = Arc::downgrade(wires);
                            vp.wire_content_id = vp.wire_content_id.wrapping_add(1);
                        }
                    }
                }
            }
        }

        Primitive {
            scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
            geometry_epoch: self.epochs.geometry_epoch,
            display_scale: Some(std::sync::Arc::clone(&self.view_state.last_display_scale)),
            viewports,
            bg_color: [0.0, 0.0, 0.0, 0.0],
            viewcube_text_color: [1.0, 1.0, 1.0, 1.0],
            selection_color,
            selection_effect,
            selection_glow: true,
            selection_widen: self.display_settings.selection_widen,
            selection_halo: self.display_settings.selection_halo,
            nav_perf: None,
            off_canvas: Vec::new(),
            layer_pick: None,
        }
    }

    /// Build a single-pane Model primitive: the viewport for tile `tile_idx`,
    /// filling the shader widget's own `bounds` (= the pane rectangle the
    /// `pane_grid` laid out). Each Model pane is its own shader widget, so the
    /// camera matrices use the pane aspect for free and the primitive owns
    /// pipeline slot `tile_idx`. The active tile renders the live camera /
    /// render-mode; the rest use their stored snapshot.
    pub(in crate::scene) fn build_viewport_for_pane(
        &self,
        bounds: Rectangle,
        tile_idx: usize,
        model_render_mode: document::entities::ViewportRenderMode,
        show_viewcube: bool,
        show_interaction: bool,
        viewcube_text_color: [f32; 4],
    ) -> Primitive {
        let hover_region = show_interaction
            .then(|| self.view_state.viewcube_hover.get())
            .flatten();
        let canvas = (bounds.width.max(1.0), bounds.height.max(1.0));
        let bg_color = [0.0, 0.0, 0.0, 0.0];
        let tiles = self.view_state.model_tiles.borrow();
        let Some(tile) = tiles.get(tile_idx) else {
            return Primitive {
                scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
                geometry_epoch: self.epochs.geometry_epoch,
                display_scale: Some(std::sync::Arc::clone(&self.view_state.last_display_scale)),
                viewports: vec![],
                bg_color,
                viewcube_text_color,
                selection_color: self.display_settings.selection_color,
                selection_effect: true,
                selection_glow: self.display_settings.selection_effect,
                selection_widen: self.display_settings.selection_widen,
                selection_halo: self.display_settings.selection_halo,
                nav_perf: None,
                off_canvas: Vec::new(),
                layer_pick: None,
            };
        };
        let active = self.view_state.active_model_tile.get();
        let is_active = tile_idx == active;
        if is_active && canvas.1 > 0.0 {
            self.set_render_aspect(canvas.0 / canvas.1);
            self.set_render_pixel_scale(canvas.0, canvas.1);
        }
        let nav_build_started = iced::time::Instant::now();
        let perf_nav = if is_active {
            self.take_nav_perf()
        } else {
            None
        };
        let camera = if is_active {
            self.view_state.camera.borrow().clone()
        } else {
            tile.camera.clone()
        };
        let inst = ViewportInstance {
            handle: Handle::NULL,
            tile_idx: Some(tile_idx),
            // Fills the whole widget (= pane); normalized rect is (0,0,1,1).
            screen_rect: Rectangle {
                x: 0.0,
                y: 0.0,
                width: canvas.0,
                height: canvas.1,
            },
            camera,
            render_mode: if is_active {
                model_render_mode
            } else {
                tile.render_mode
            },
            active: is_active,
            grid_on: tile.grid_on,
            spacing: tile.spacing,
            paper_sheet: false,
            sheet_over: false,
        };
        let force = self.refresh_consume(self.instance_id_for(&inst));
        let viewports = self
            .viewport_data_for(
                &inst,
                canvas,
                hover_region,
                show_viewcube,
                show_interaction,
                force,
            )
            .into_iter()
            .collect();
        let perf_nav = perf_nav.map(|mut sample| {
            sample.build_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
            sample
        });
        Primitive {
            scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
            geometry_epoch: self.epochs.geometry_epoch,
            display_scale: Some(std::sync::Arc::clone(&self.view_state.last_display_scale)),
            viewports,
            bg_color,
            viewcube_text_color,
            selection_color: self.display_settings.selection_color,
            selection_effect: true,
            selection_glow: self.display_settings.selection_effect,
            selection_widen: self.display_settings.selection_widen,
            selection_halo: self.display_settings.selection_halo,
            nav_perf: perf_nav,
            // A Model pane fills its own widget: no viewport of it is off.
            off_canvas: Vec::new(),
            layer_pick: self.take_layer_pick_source(),
        }
    }

    /// Build one `ViewportData` from a `ViewportInstance`: gathers the
    /// viewport's geometry (full model for the Model view / `Handle::NULL`,
    /// or the layer-frozen subset for a paper viewport), its camera
    /// uniforms, and the normalized screen rectangle.
    fn viewport_data_for(
        &self,
        inst: &ViewportInstance,
        canvas: (f32, f32),
        hover_region: Option<usize>,
        show_viewcube: bool,
        show_interaction: bool,
        force_rasterize: bool,
    ) -> Option<ViewportData> {
        // Cumulative stage times for the PERF trace: which step of building a
        // viewport's data is slow after an edit. The clock covers the whole
        // body, the wire-source acquisition included — it used to start after
        // that acquisition, one line below the `vp_mark("wires")` meant to
        // report it, so `vp-build wires=` read 0.0 ms however long it took and
        // an edit frame measured at `build=141.52ms` reported 0.0 ms for every
        // stage it had.
        let vp_started = crate::perf::enabled().then(iced::time::Instant::now);
        let vp_mark = |stage: &str| {
            if let Some(started) = vp_started {
                crate::perf_record!(
                    "[perf] vp-build {stage}={:.1}ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
        };
        let display = self.viewport_display_settings(inst);
        let mut flags = render_mode_flags(inst.render_mode);
        if let Some(style) = display.visual_style.as_ref() {
            if flags.mesh_fill && style.face_lighting_quality == 1 {
                flags.flat_shade = true;
            }
        }
        let view_wireframe = !flags.face3d_fill;

        // Clip the viewport rect to the canvas; size the per-viewport MSAA
        // / depth / resolve textures to that visible portion. Sizing them
        // to the full vp rect would blow past wgpu's per-dimension texture
        // limit (8192 on common GPUs) once paper-space zoom grows the rect
        // far enough off the canvas.
        let full = inst.screen_rect;
        if full.width <= 0.0 || full.height <= 0.0 {
            return None;
        }
        let visible_x = full.x.max(0.0);
        let visible_y = full.y.max(0.0);
        let visible_x_end = (full.x + full.width).min(canvas.0);
        let visible_y_end = (full.y + full.height).min(canvas.1);
        let visible_w = (visible_x_end - visible_x).max(0.0);
        let visible_h = (visible_y_end - visible_y).max(0.0);
        if visible_w < 1.0 || visible_h < 1.0 {
            return None;
        }
        let uo = ((visible_x - full.x) / full.width).clamp(0.0, 1.0);
        let vo = ((visible_y - full.y) / full.height).clamp(0.0, 1.0);
        let us = (visible_w / full.width).clamp(0.0, 1.0);
        let vs = (visible_h / full.height).clamp(0.0, 1.0);

        // Normal editing uses camera-independent resident wires. In
        // read-only low-memory mode a Model view can use a padded region
        // instead. Both stamp a stable generation while their contents
        // match, so the GPU upload, Face3D split and SDF gather can be reused.
        let (source, wire_source): (WireSet, &str) = if let Some(tile_idx) = inst.tile_idx {
            let aspect = if full.height > 0.0 {
                full.width / full.height
            } else {
                1.0
            };
            (
                self.bounded_model_wires(&inst.camera, aspect)
                    .map(WireSet::from)
                    .unwrap_or_else(|| {
                        self.model_tile_wires_arc(tile_idx, &inst.camera, aspect, full.height)
                    }),
                "tile",
            )
        } else if inst.paper_sheet {
            // The sheet renders the paper block's own entities + viewport
            // borders — NOT the projected viewport content (the GPU content
            // viewports draw that themselves).
            (self.paper_sheet_wires_arc(), "sheet")
        } else if inst.handle == document::Handle::NULL {
            (self.entity_wires_arc(), "entity")
        } else {
            (
                self.model_wires_for_viewport_arc(inst.handle, full.height),
                "viewport",
            )
        };
        let source = if inst.paper_sheet {
            source
        } else {
            let viewport = (inst.tile_idx.is_none() && !inst.handle.is_null()).then_some(inst.handle);
            self.wires_seen_by(source, &inst.camera, viewport)
        };
        let WireSet { wires: base_arc, points } = source;
        // Which source paid, and for how many wires: the four branches are
        // very different amounts of work and the cumulative stage line cannot
        // tell them apart.
        if let Some(started) = vp_started {
            crate::perf_record!(
                "[perf] vp-wires {:>7.2}ms source={} wires={}",
                started.elapsed().as_secs_f64() * 1000.0,
                wire_source,
                base_arc.len(),
            );
        }
        vp_mark("wires");
        let source_gen = self.tessellation.last_model_wire_gen.get();
        let styled_fill_source = Arc::clone(&base_arc);
        // The point clouds this view alone does not show.
        let concealed = inst.tile_idx.map(|tile| self.hidden_clouds_of(tile)).unwrap_or_default();
        let look = inst.tile_idx.map(|tile| self.cloud_look_of(tile)).unwrap_or_default();
        // A content viewport of a sheet that displays its plot styles draws
        // the shared base, recoloured once for every view, and an overlay of
        // its own (`view_arena_base`): only the overlay needs recolouring.
        // Its set is left as it is here and recoloured whole further down
        // only if the viewport draws it itself. Recolouring every
        // viewport's whole set kept a copy of the model per viewport.
        let overlay_styling = self.display_plot_style().is_some()
            && !inst.paper_sheet
            && inst.tile_idx.is_none()
            && inst.handle != document::Handle::NULL
            && !self.is_bounded_model_source(&styled_fill_source)
            && crate::scene::wire_gpu_patch_enabled();
        let (base_arc, styled_gen) = if overlay_styling {
            (base_arc, source_gen)
        } else {
            self.display_styled_wires(base_arc, source_gen)
        };
        self.tessellation.last_model_wire_gen.set(styled_gen);
        let points = self.display_styled_points(points);
        vp_mark("styled");
        // A sheet with entities after the first content viewport in draw order
        // draws in two passes, under and over the viewports.
        let sheet_split = self.sheet_split_for(inst, show_interaction);
        if inst.sheet_over && sheet_split.is_none() {
            return None;
        }
        let base_arc = match &sheet_split {
            Some(split) => self.caches.paper_sheet_split_cache.borrow_mut().wires.part(
                &base_arc,
                split.key,
                inst.sheet_over,
                |w| split.is_over_name(&w.name),
            ),
            None => base_arc,
        };
        let points = match &sheet_split {
            Some(split) => self.split_points(points, split, inst.sheet_over),
            None => points,
        };
        // Wire-buffer content id for the upload gate. Preview / interim wires
        // are NOT part of this buffer anymore (they go in a separate per-frame
        // overlay buffer below), so the base id is the source's stable content
        // gen — a drag or camera move never re-uploads the base wire set.
        let wire_content_id = match &sheet_split {
            Some(split) => (styled_gen ^ split.key.wrapping_mul(0x9E37_79B9_7F4A_7C15))
                .wrapping_mul(2)
                .wrapping_add(u64::from(inst.sheet_over)),
            None => styled_gen,
        };
        // The frames of the point clouds this view does not show leave a copy
        // of the set, under an id of its own.
        let concealing = inst.tile_idx.and_then(|tile| self.wires_without_hidden_clouds(tile, &base_arc));
        let (base_arc, wire_content_id, concealing) = match concealing {
            Some((wires, sig)) => (wires, (wire_content_id ^ sig.rotate_left(13)).wrapping_mul(0x9E37_79B9_7F4A_7C15), true),
            None => (base_arc, wire_content_id, false),
        };
        let wire_patch = if sheet_split.is_some() || concealing {
            None
        } else {
            self.model_wire_patch_for(wire_content_id)
        };
        // Split Face3D wires from the rest. The split is content-only (keyed
        // by the wire-set content id), so while the geometry is unchanged it's
        // memoized rather than re-walking every wire (handle lookup + clone)
        // each frame — for every source, since all ids are stable now.
        let (face3d_wires, other_arc) = {
            let cached = {
                self.caches.split_cache
                    .borrow()
                    .get(&wire_content_id)
                    .cloned()
            };
            let inherited_empty = if let Some((base, patch)) = wire_patch.as_ref() {
                if patch.face_pass_changed {
                    None
                } else {
                    self.caches.split_cache
                        .borrow()
                        .get(base)
                        .filter(|(_, others, _)| others.is_none())
                        .cloned()
                }
            } else {
                None
            };
            let incremental = if cached.is_none() && inherited_empty.is_none() {
                wire_patch.as_ref().and_then(|(base, patch)| {
                    if patch.face_pass_changed || patch.rebuild_handle_index || patch.changes.len() != 1
                        || patch.index_edits.len() != 1
                    {
                        return None;
                    }
                    let previous = self.caches.split_cache.borrow_mut().remove(base)?;
                    patch_face3d_split(previous, &base_arc, patch)
                })
            } else {
                None
            };
            if incremental.is_some() && crate::perf::enabled() {
                crate::perf_record!("[perf] face3d-split-patch hit=true");
            }
            let (fa, oa, face_slots) = cached.or(inherited_empty).or(incremental).unwrap_or_else(|| {
                // No Face3D wire at all (pure 2-D drawings, mesh imports):
                // "others" would be a wire-for-wire copy of the base set —
                // mark it `None` and use the base set directly instead of
                // duplicating it (#358). The base Arc itself must not be
                // stored in the cache (see the `split_cache` field docs).
                let (fa, oa, face_slots) = if !self.has_face3d() {
                    (Arc::new(Vec::new()), None, Arc::new(Vec::new()))
                } else {
                    let face3d_handles: rustc_hash::FxHashSet<u64> = self
                        .session.document
                        .entities()
                        .filter_map(|e| match e {
                            EntityType::Face3D(f) => Some(f.common.handle.value()),
                            _ => None,
                        })
                        .collect();
                    if face3d_handles.is_empty() {
                        (Arc::new(Vec::new()), None, Arc::new(Vec::new()))
                    } else if base_arc.iter().any(|w| {
                        w.name
                            .parse::<u64>()
                            .ok()
                            .is_some_and(|v| face3d_handles.contains(&v))
                    }) {
                        let (f, o, slots) = split_face3d_wires_with_slots(&base_arc, &face3d_handles);
                        (Arc::new(f), Some(Arc::new(o)), Arc::new(slots))
                    } else {
                        (Arc::new(Vec::new()), None, Arc::new(Vec::new()))
                    }
                };
                (fa, oa, face_slots)
            });
            // Keep enough entries for one frame, while bounding whole-set copies.
            let cap = self.frame_wire_set_count() + 1;
            let mut cache = self.caches.split_cache.borrow_mut();
            if !cache.contains_key(&wire_content_id) && cache.len() > cap {
                cache.clear();
            }
            cache.entry(wire_content_id)
                .or_insert_with(|| (fa.clone(), oa.clone(), face_slots));
            (fa, oa.unwrap_or_else(|| Arc::clone(&base_arc)))
        };
        // Without its 3D faces the set drawn is a copy of the source set, and
        // the patch's index edits address the source: a selected object was
        // found nowhere and showed no highlight. Rebuild the index instead.
        let wire_patch = if Arc::ptr_eq(&other_arc, &base_arc) {
            wire_patch
        } else {
            wire_patch.map(|(base, patch)| (base, patch.for_derived_set()))
        };
        // Base wire set — the cached `other` Arc directly, never cloned to
        // append overlays. Preview / interim wires ride in their own small
        // per-frame buffer so the (potentially huge) base buffer stays resident
        // and unchanged while a command preview or grip drag is live.
        let all_wires = other_arc;
        vp_mark("split");
        // Per-viewport frozen-layer set for a paper content viewport. Content
        // viewports hide special fills, media, meshes and lights on VP-frozen
        // layers too, matching the already-filtered resident wire set.
        // Computed once here and shared with the arena-base build below,
        // which previously recomputed it identically per frame.
        let vp_frozen: rustc_hash::FxHashSet<Handle> = if !inst.paper_sheet
            && inst.tile_idx.is_none()
            && inst.handle != document::Handle::NULL
        {
            self.viewport_hidden_handles(inst.handle)
        } else {
            rustc_hash::FxHashSet::default()
        };
        let arena_base = (!inst.paper_sheet
            && sheet_split.is_none()
            && !self.is_bounded_model_source(&styled_fill_source)
            && crate::scene::wire_gpu_patch_enabled())
        .then(|| {
            // The base holds the frames this view leaves out.
            let clouds = if concealing { concealed.iter().copied().collect() } else { Default::default() };
            self.view_arena_base(inst, &all_wires, wire_content_id, &vp_frozen, &clouds, overlay_styling)
        })
        .flatten();
        // The set left unstyled above: drawn by the viewport itself after all,
        // it is recoloured whole; over the base, only its 3D faces, which the
        // face pass draws from it. The two halves of the split are recoloured
        // apart, under keys of their own when the split took faces out.
        let (all_wires, face3d_wires, wire_content_id, wire_patch) = if overlay_styling {
            let split = !Arc::ptr_eq(&all_wires, &base_arc);
            let faces_key = wire_content_id.rotate_left(17) ^ 0xFACE_3D00_0000_0001;
            let face3d_wires = if face3d_wires.is_empty() {
                face3d_wires
            } else {
                self.display_styled_wires(face3d_wires, faces_key).0
            };
            if arena_base.is_some() {
                (all_wires, face3d_wires, wire_content_id, None)
            } else {
                let key = if split { wire_content_id.rotate_left(29) ^ 0x0711_E450_0000_0001 } else { wire_content_id };
                let (wires, gen) = self.display_styled_wires(all_wires, key);
                self.tessellation.last_model_wire_gen.set(gen);
                (wires, face3d_wires, gen, None)
            }
        } else {
            (all_wires, face3d_wires, wire_content_id, wire_patch)
        };
        // A live overlay belongs to one drawing space, but every viewport that
        // displays that space must project the same world-space preview. In a
        // paper layout, model-space overlays go to all content viewports while
        // paper-space overlays stay on the sheet. This also keeps model-space
        // coordinates out of the full-canvas sheet pass (#540).
        let show_live_overlay = show_interaction
            && if self.session.current_layout == "Model" {
                true
            } else if self.session.active_viewport.is_some() {
                !inst.paper_sheet
            } else {
                // The sheet's overlay draws on its topmost pass.
                inst.paper_sheet && (inst.sheet_over || sheet_split.is_none())
            };
        let (selected_annotation_context_wires, other_scale_wires, annotation_context_wires) =
            if show_live_overlay {
                let (selected, other_scales) = self.annotation_context_highlight_parts(inst, true);
                (selected, other_scales, self.annotation_context_highlight_wires(inst, false))
            } else {
                (Arc::new(Vec::new()), Arc::new(Vec::new()), Arc::new(Vec::new()))
            };
        vp_mark("annotation-highlight");
        // 2D wireframe draws no cloud points; the clouds show their extents
        // and a message there instead (drawn with the live overlays).
        let wireframe_2d = inst.render_mode == document::entities::ViewportRenderMode::Wireframe2D;
        let cloud_2d_wires = if wireframe_2d && show_live_overlay && !inst.paper_sheet {
            self.point_cloud_2d_wires(&concealed)
        } else {
            Vec::new()
        };
        let (indicator_wires, indicator_hatches) = if show_live_overlay {
            let pixel = 2.0 * inst.camera.ortho_size() as f64 / f64::from(full.height.max(1.0));
            let (wires, mut hatches) = self.table_indicator_overlay(pixel);
            hatches.extend(self.anno_monitor_overlay(pixel));
            (wires, hatches)
        } else {
            (Vec::new(), Vec::new())
        };
        // VPAREAS: the layout viewports' areas, in the Model tab only.
        let viewport_area_wires =
            if show_live_overlay && !inst.paper_sheet && self.session.current_layout == "Model" {
                self.viewport_area_wires()
            } else {
                Arc::new(Vec::new())
            };
        let scene_markers = if show_live_overlay && !inst.paper_sheet {
            self.scene_markers()
        } else {
            Arc::default()
        };
        let (interim_wire, command_preview) = self.shown_rubber_band();
        let mut preview_wires = if !show_live_overlay
            || (interim_wire.is_none()
                && command_preview.is_empty()
                && self.highlights.constraint_hover_wires.is_empty()
                && self.highlights.followed_source_wires.is_empty()
                && self.highlights.ducs_face_wires.is_empty()
                && self.highlights.part_hover_wires.is_empty()
                && self.highlights.picked_face_wires.is_empty()
                && self.session.selection_set.boundaries.is_empty()
                && self.highlights.cv_net_wires.is_empty()
                && cloud_2d_wires.is_empty()
                && self.previews.temp_graphics.is_empty()
                && self.previews.kept_temp_graphics.is_empty()
                && self.previews.plugin_overlays.is_empty()
                && indicator_wires.is_empty()
                && viewport_area_wires.is_empty()
                && scene_markers.is_empty()
                && other_scale_wires.is_empty())
        {
            Arc::new(Vec::new())
        } else {
            // Exact capacity over every source extended below (the previous
            // estimate counted only three of them, so the Vec regrew).
            let mut v: Vec<WireModel> = Vec::with_capacity(
                usize::from(interim_wire.is_some())
                    + command_preview.len()
                    + self.highlights.constraint_hover_wires.len()
                    + self.highlights.followed_source_wires.len()
                    + self.highlights.ducs_face_wires.len()
                    + self.highlights.part_hover_wires.len()
                    + self.highlights.picked_face_wires.len()
                    + self.highlights.cv_net_wires.values().map(Vec::len).sum::<usize>()
                    + cloud_2d_wires.len()
                    + self.previews.temp_graphics.len()
                    + self.previews.kept_temp_graphics.len()
                    + self.previews.plugin_overlays.len()
                    + indicator_wires.len()
                    + viewport_area_wires.len()
                    + scene_markers.len()
                    + other_scale_wires.len(),
            );
            if let Some(iw) = interim_wire {
                v.push(iw.clone());
            }
            v.extend(command_preview.iter().cloned());
            v.extend(self.highlights.constraint_hover_wires.iter().cloned());
            v.extend(self.highlights.followed_source_wires.iter().cloned());
            v.extend(self.highlights.ducs_face_wires.iter().cloned());
            v.extend(self.highlights.part_hover_wires.iter().cloned());
            v.extend(self.highlights.picked_face_wires.iter().cloned());
            v.extend(self.session.selection_set.boundaries.iter().flat_map(|picked| &picked.outline).map(
                |points| WireModel::halo("boundary", points.clone(), WireModel::SELECTED),
            ));
            v.extend(self.highlights.cv_net_wires.values().flatten().cloned());
            v.extend(cloud_2d_wires);
            v.extend(self.previews.temp_graphics.iter().cloned());
            v.extend(self.previews.kept_temp_graphics.iter().cloned());
            // S09: a plugin's staged provisional overlays draw beside the
            // tool temporary graphics; a REGEN and a tool's own clears never
            // touch them (the overlay store owns their lifetime).
            v.extend(self.previews.plugin_overlays.iter().cloned());
            v.extend(indicator_wires);
            v.extend(viewport_area_wires.iter().cloned());
            v.extend(scene_markers.iter().cloned());
            // A selected annotative object's other scale representations,
            // dimmed and drawn as they are (no halo).
            v.extend(other_scale_wires.iter().cloned());
            Arc::new(v)
        };
        // What a command points at goes to the halo mask, the rest is drawn.
        let halo_wires = if preview_wires.iter().any(WireModel::is_halo) {
            // Partition by move: the Arc above is a fresh local allocation,
            // so try_unwrap succeeds and no wire is cloned a second time
            // (the fallback clone only fires if it were ever shared).
            let owned_wires: Vec<WireModel> = match Arc::try_unwrap(preview_wires) {
                Ok(wires) => wires,
                Err(shared) => (*shared).clone(),
            };
            let (halo, drawn): (Vec<WireModel>, Vec<WireModel>) =
                owned_wires.into_iter().partition(WireModel::is_halo);
            preview_wires = Arc::new(drawn);
            Arc::new(halo)
        } else {
            Arc::new(Vec::new())
        };
        let selection_hatches = if show_live_overlay {
            self.selected_hatch_overlay_models()
        } else {
            Arc::new(Vec::new())
        };
        let preview_hatches = if show_live_overlay {
            let hatches = Arc::clone(&self.previews.preview_hatches);
            if indicator_hatches.is_empty() {
                hatches
            } else {
                let mut all = (*hatches).clone();
                all.extend(indicator_hatches);
                Arc::new(all)
            }
        } else {
            Arc::new(Vec::new())
        };
        vp_mark("preview-hatches");

        let lighting_block = if inst.paper_sheet {
            self.current_layout_block_handle()
        } else {
            self.content_render_block_handle()
        };

        // Build the camera at the *full* viewport's aspect so the ortho
        // frustum matches what the viewport entity stores, then post-
        // multiply by a clip-space "zoom into the visible sub-rect" that
        // maps the visible portion to NDC [-1, 1]. Geometry passes
        // rasterize into a visible-sized MSAA, so `viewport_size` (used
        // by the wire shader to extrude line thickness in screen pixels)
        // must be the visible size — but `world_per_pixel` is invariant
        // under cropping (full_h cancels with vs) so the value computed
        // from the full bounds is the one we want.
        let full_bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: full.width.max(1.0),
            height: full.height.max(1.0),
        };
        let mut uniforms = Uniforms::new(&inst.camera, full_bounds, self.lineweights_shown());
        if self.session.current_layout == "Model" {
            uniforms.lineweight_scale = -self.display_settings.model_lineweight_scale;
        } else {
            let paper_per_pixel = 2.0 * self.view_state.camera.borrow().ortho_size() / canvas.1.max(1.0);
            let paper_units_per_mm = self.paper_space_unit_factor() as f32;
            uniforms.lineweight_scale = paper_units_per_mm / paper_per_pixel / MM_TO_PX;
        }

        // Model space: scale linetypes by the current annotation scale's ratio
        // (1:100 draws them 100 times longer) so they match a paper-space
        // viewport at that scale. The ratio alone: a linetype is defined in
        // drawing units, so the paper-millimetre conversion that
        // `annotation_scale` carries shrank a metre drawing's dashes 1000
        // times, below a pixel, and they drew solid (#2036).
        if self.session.current_layout == "Model" {
            if let Some(ratio) = model_linetype_ratio(&self.session.document) {
                uniforms.linetype_scale = ratio;
            }
        } else if !inst.paper_sheet && inst.handle != Handle::NULL {
            if let Some(factor) = self.viewport_psltscale_factor(inst.handle) {
                uniforms.linetype_scale = factor;
            }
        }
        if preview_wires.iter().any(|wire| wire.name == "from_guide") {
            scale_from_guide_dashes(
                Arc::make_mut(&mut preview_wires).as_mut_slice(),
                uniforms.world_per_pixel,
                uniforms.linetype_scale,
            );
        }
        // Crop the rotation-only RTE view-projection to the visible sub-rect.
        uniforms.view_rot = crop_view_proj(uniforms.view_rot, uo, vo, us, vs);
        uniforms.viewport_size = [visible_w, visible_h];
        uniforms.flat_shade = if flags.flat_shade { 1.0 } else { 0.0 };
        uniforms.transparency_enable = if self.display_settings.transparency_display { 1.0 } else { 0.0 };
        uniforms.highlight_widen = self.display_settings.selection_widen;
        uniforms.edge_rgb = crate::scene::pipeline::uniforms::edge_rgb_bits(self.display_settings.edge_color);
        uniforms.viewport_background = display.background.base;
        let sharp_lines = if self.display_settings.line_smoothing { 0.0 } else { 1.0 };
        uniforms.view_tone = [
            display.brightness,
            display.contrast,
            crate::scene::pipeline::uniforms::pack_adapt_bg(self.current_bg()),
            sharp_lines,
        ];
        uniforms.background_top = display.background.colors[0];
        uniforms.background_middle = display.background.colors[1];
        uniforms.background_bottom = display.background.colors[2];
        uniforms.background_aux0 = display.background.colors[3];
        uniforms.background_aux1 = display.background.colors[4];
        uniforms.background_params = display.background.params;
        uniforms.background_image_params = display.background.image_params;
        uniforms.background_image_transform = display.background.image_transform;
        uniforms.environment_params = display.background.environment_params;
        let environment_scale = (inst.camera.fov_y * 0.5).tan().max(1e-4);
        uniforms.environment_view = glam::Mat4::from_quat(inst.camera.rotation)
            * glam::Mat4::from_scale(glam::Vec3::new(
                visible_w / visible_h.max(1.0) * environment_scale,
                environment_scale,
                1.0,
            ));
        uniforms.fog_color = display.background.fog_color;
        uniforms.fog_params = display.background.fog_params;
        uniforms.fog_distances = display.background.fog_distances;
        if let Some(style) = display.visual_style.as_ref() {
            let opacity = if style.face_modifier & 1 != 0 {
                style.face_opacity
            } else {
                1.0
            };
            let highlight = if style.face_modifier & 2 != 0 {
                (style.face_specular / 100.0).clamp(0.0, 1.0)
            } else {
                crate::scene::pipeline::uniforms::DEFAULT_HIGHLIGHT
            };
            uniforms.visual_style = [
                style.face_color_mode as f32,
                opacity,
                highlight,
                (style.brightness / 10.0).clamp(-1.0, 1.0),
            ];
            uniforms.visual_style_color = style.mono_color.unwrap_or([1.0, 1.0, 1.0, 1.0]);
        } else if flags.hidden_line {
            // Hidden Line with no style object of its own paints faces in the
            // background colour, as the Hidden style does. Its meshes only
            // write depth, so this leaves out the hatch fills alone.
            uniforms.visual_style[0] = crate::scene::pipeline::uniforms::BACKGROUND_FACE_COLOR_MODE;
        }
        vp_mark("before-lighting");
        self.apply_document_lighting(&mut uniforms, lighting_block, &vp_frozen, inst);
        vp_mark("lighting");

        // `screen_rect` carries the *visible* sub-rectangle in normalized
        // canvas coords — that's what `Pipeline::prepare` uses to size
        // the per-viewport textures and what `Primitive::render` uses to
        // pick the surface destination. The UV crop uniform reads as
        // identity here, since the texture already covers exactly the
        // visible portion.
        let screen_rect = Rectangle {
            x: visible_x / canvas.0,
            y: visible_y / canvas.1,
            width: visible_w / canvas.0,
            height: visible_h / canvas.1,
        };

        // The paper sheet instance renders only the paper layout block's own
        // fills (plus a synthetic white fill for the printable area) — NOT the
        // model-block hatches. Those belong inside the floating content
        // viewports; rendering them on the full-canvas sheet would let them
        // bleed past the viewport borders whenever model coords overlap the
        // paper area. Content viewport model builders are block-filtered too;
        // the scissor only clips their already-correct Model Space set.
        let (hatches, wipeout_hatches, paper_images) = if inst.paper_sheet {
            let (hatches, wipeouts, mut images) =
                // Selection shows as a halo (`selection_hatches`), never in the fills.
                self.paper_sheet_render_models_for_view(false);
            let mut wipeouts = wipeouts;
            if let Some(split) = &sheet_split {
                let over = |e: &Option<Handle>| e.is_some_and(|h| split.is_over(h.value()));
                let mut cache = self.caches.paper_sheet_split_cache.borrow_mut();
                wipeouts = cache.wipeouts.part(&wipeouts, split.key, inst.sheet_over, |h| over(&h.entity));
                images = cache.images.part(&images, split.key, inst.sheet_over, |i| over(&i.entity));
            }
            (hatches, wipeouts, Some(images))
        } else {
            let hatches = self.hatch_models_for_viewport(inst.handle, &vp_frozen, false);
            vp_mark("hatch-models");
            let wipeouts = self.wipeout_models_for_viewport(inst.handle, &vp_frozen);
            let wipeouts = self.masks_facing(wipeouts, &inst.camera, inst.handle);
            vp_mark("wipeout-models");
            (hatches, wipeouts, None)
        };
        vp_mark("hatches");
        let viewport_scale = if inst.paper_sheet {
            1.0
        } else {
            self.session.document
                .get_entity(inst.handle)
                .and_then(|entity| match entity {
                    EntityType::Viewport(viewport) => Some(vp_effective_scale(
                        viewport.custom_scale,
                        viewport.view_height,
                        viewport.height,
                    )),
                    _ => None,
                })
                .unwrap_or(1.0)
        };
        let pattern_scale = (self.paper_space_unit_factor() / viewport_scale.max(1.0e-9)) as f32;
        let styled_wire_fills =
            self.display_styled_wire_fills(&styled_fill_source, source_gen, pattern_scale);
        let mut hatches = self.display_styled_hatches(
            hatches,
            styled_wire_fills.as_ref().filter(|fills| !fills.is_empty()),
            pattern_scale,
        );
        if let Some(split) = &sheet_split {
            hatches = self.caches.paper_sheet_split_cache.borrow_mut().hatches.part(
                &hatches,
                split.key,
                inst.sheet_over,
                |h| h.entity.is_some_and(|e| split.is_over(e.value())),
            );
        }
        vp_mark("styled-hatches");
        let images = if let Some(images) = paper_images {
            images
        } else {
            self.images_facing(self.images_for_viewport(inst.handle, &vp_frozen), &inst.camera, inst.handle)
        };
        let images = self.plan_images_for_view(inst, images);
        vp_mark("images");
        // The paper sheet shows the layout's own 2-D content (fills, borders,
        // annotation) — never the model's 3-D solids. Those are drawn inside
        // the floating content viewports, whose model camera + per-viewport
        // scissor place and clip them correctly. Feeding the model mesh set to
        // the sheet piles every solid onto the paper origin, because the sheet
        // camera works in paper coordinates, not model space — the same reason
        // the sheet excludes model hatches and wires above.
        let meshes = if inst.paper_sheet {
            Arc::new(Vec::new())
        } else {
            self.with_arch_bodies(
                self.meshes_for_viewport(inst.handle, &vp_frozen),
                &inst.camera,
                inst.handle,
                &vp_frozen,
            )
        };
        let point_clouds = if inst.sheet_over {
            Arc::default()
        } else {
            let camera = &inst.camera;
            let half_h = f64::from(camera.ortho_size());
            let view = Self::cloud_view_id(inst.handle, inst.tile_idx);
            let focus = (full.height > 0.0 && half_h.is_finite() && half_h > 0.0).then(|| {
                crate::scene::model::point_cloud::ViewFocus {
                    view,
                    center: camera.target.to_array(),
                    right: (camera.rotation * glam::Vec3::X).as_dvec3().to_array(),
                    up: (camera.rotation * glam::Vec3::Y).as_dvec3().to_array(),
                    half: [half_h * f64::from(full.width / full.height), half_h],
                }
            });
            self.point_clouds_for_viewport(
                inst.handle,
                &vp_frozen,
                inst.paper_sheet || wireframe_2d,
                view,
                &concealed,
                &look,
                focus,
            )
        };
        vp_mark("meshes-clouds");

        // SDF text quads (behind OCS_TEXT_SDF). The glyph quads ride on each
        // entity's own wire (produced by the tessellator, transformed for
        // block instances by the block-expand loop), so here we simply gather
        // them from this viewport's wire set. This covers model text, block-
        // internal text and the paper sheet's own annotation alike — each set
        // draws only the text that belongs to it. Cached on the wire content
        // id so an unchanged wire set is not re-walked every frame.
        // The reuse fallback inside the gather is keyed per wire SOURCE — the
        // sheet, a Model tile, a content viewport and the implicit view carry
        // different glyph sets even at the same geometry epoch (#403). Paper
        // sheets must also include their layout block: switching layouts does
        // not change the geometry epoch, and a role-only key reused the prior
        // sheet's glyph coordinates while its wires moved correctly. Nor does
        // splitting the sheet at the viewports: a capture draws it whole, and
        // took the empty text of the pass under them for its own. Tiles
        // share the resident Model set, so they share one key; tiles and the
        // implicit view mix in the current layout block (BEDIT swaps sets
        // without a geometry delta, and a fixed tile key kept drawing the
        // drawing's text inside the block editor, #3685).
        let text_source_key: u64 = if self.is_bounded_model_source(&styled_fill_source) {
            0x8000_0000_0000_0000 | wire_content_id
        } else if inst.tile_idx.is_some() {
            0x1000_0000_0000_0000 | self.current_layout_block_handle().value()
        } else if inst.paper_sheet {
            0x2000_0000_0000_0000
                | u64::from(inst.sheet_over) << 59
                | u64::from(sheet_split.is_some()) << 58
                | self.current_layout_block_handle().value()
        } else if inst.handle == document::Handle::NULL {
            0x4000_0000_0000_0000 | self.current_layout_block_handle().value()
        } else {
            0x3000_0000_0000_0000 | inst.handle.value()
        };
        let draw_depths = self.draw_depth_map();
        vp_mark("meshes-depths");
        // Over a shared base, the base's glyphs (shared by every view of it)
        // and the overlay's apart. A view freezing layers draws the base's
        // without those of the objects it hides, as its arena does: one set
        // for every view hiding the same objects.
        let mut arena_base = arena_base;
        let text_verts = match arena_base.as_mut().and_then(|base| Some((base.wires.upgrade()?, base))) {
            Some((base_wires, base)) => {
                base.overlay_text = self.gather_text_verts(
                    &base.overlay,
                    base.overlay_id,
                    0x6000_0000_0000_0000 | (base.overlay_id >> 4),
                    &draw_depths,
                );
                match base.hidden.as_deref() {
                    Some(hidden) => {
                        let content = {
                            use std::hash::{Hash, Hasher};
                            let mut hasher = rustc_hash::FxHasher::default();
                            (base.content_id, base.hidden_sig).hash(&mut hasher);
                            hasher.finish()
                        };
                        self.gather_shown_text_verts(
                            &base_wires,
                            content,
                            0x7000_0000_0000_0000 | (base.hidden_sig >> 4),
                            Some(hidden),
                            &draw_depths,
                        )
                    }
                    None => self.gather_text_verts(&base_wires, base.content_id, 0x5000_0000_0000_0000, &draw_depths),
                }
            }
            None => self.gather_text_verts(&all_wires, wire_content_id, text_source_key, &draw_depths),
        };
        vp_mark("text");
        // Grip-drag / command-preview glyphs, excluded from the epoch-cached base
        // gather above. Two sources, both tiny (one operation's worth) and walked
        // per frame: the overlay wires' own glyphs (MOVE / COPY / ROTATE / SCALE /
        // STRETCH / MIRROR ghosts carry text_verts) and `self.previews.preview_text` (the
        // grip-slide fast path, which emits bare glyphs with empty preview_wires).
        // The two never overlap — a slide leaves preview_wires empty — so a plain
        // concat is correct, no double-draw (issue #316).
        let preview_text_verts = {
            let mut pv: Vec<crate::scene::pipeline::text_gpu::TextVertex> = Vec::new();
            for w in preview_wires.iter() {
                if !w.text_verts.is_empty() {
                    pv.extend_from_slice(&w.text_verts);
                }
            }
            if show_live_overlay {
                pv.extend_from_slice(&self.previews.preview_text);
            }
            Arc::new(pv)
        };
        // Stable per-viewport identity, so a reused pipeline slot can tell it
        // changed occupant and reset its caches.
        let instance_id = self.render_instance_id(inst);
        // A paper content viewport with a non-rectangular clip entity gets its
        // boundary projected into this render target's NDC (paper shape mapped
        // through the same visible-sub-rect crop as the content). Rectangular
        // viewports, the paper sheet and Model tiles clip via their own render
        // rectangle and need no stencil boundary.
        let clip_boundary_ndc = if !inst.paper_sheet
            && inst.tile_idx.is_none()
            && inst.handle != document::Handle::NULL
            && self.session.current_layout != "Model"
        {
            Arc::new(self.viewport_clip_boundary_ndc(inst.handle, uo, vo, us, vs))
        } else {
            Arc::new(vec![])
        };
        let navigating = !inst.paper_sheet && self.navigating_lod();
        let from_above = 2.0 * f32::from(u8::from(
            inst.camera.projection == crate::scene::view::camera::Projection::Orthographic
                && (inst.camera.rotation * glam::Vec3::NEG_Z).z < -0.999_999,
        ));
        let point_cloud_light = {
            use crate::scene::model::point_cloud::{setting, setting_value};
            let value = |name| setting(name).map_or(0, |s| setting_value(&self.session.document, s)) as f32;
            // Lit only in the shaded styles, as the reference.
            let lighting = if flags.mesh_fill && !flags.hidden_line {
                value("POINTCLOUDLIGHTING")
            } else {
                0.0
            };
            let source = value("POINTCLOUDLIGHTSOURCE");
            // The lights follow the view (measured from the reference in
            // view coordinates: right, up, toward the viewer): the default
            // lighting is a key light from the upper left and a fill light
            // from the lower right, the other source one light from above.
            let view = |x: f32, y: f32, z: f32| {
                (inst.camera.rotation * glam::Vec3::new(x, y, z)).normalize_or(glam::Vec3::Z)
            };
            // Hand-tuned light-direction fixture: the `0.318` component only
            // looks like 1/π, so keep the tuned value verbatim.
            #[allow(clippy::approx_constant)]
            let (first, second) = if source > 0.5 {
                (view(-0.034, 0.987, 0.158), glam::Vec3::ZERO)
            } else {
                (view(-0.512, 0.500, 0.698), view(0.834, -0.451, 0.318))
            };
            // While the view moves, POINTCLOUDRTDENSITY per cent of the points.
            let fraction = if navigating {
                value("POINTCLOUDRTDENSITY") / 100.0
            } else {
                1.0
            };
            // One place in the draw order for all of the view's clouds, that of
            // the last one: among themselves their true depth decides.
            let order = point_clouds
                .entities
                .iter()
                .filter_map(|cloud| draw_depths.get(&cloud.value()))
                .map(|[order, _]| *order)
                .fold(0.0, f32::max)
                + crate::scene::pipeline::mesh_gpu::backdrop_order(
                    point_clouds
                        .entities
                        .iter()
                        .all(|cloud| self.session.document.get_entity(*cloud).is_some_and(crate::scene::backdrop::is_backdrop)),
                );
            [
                lighting, source, fraction, 0.0, first.x, first.y, first.z, order, second.x,
                second.y, second.z, 0.0,
            ]
        };
        // Cached per (selection, hover) generation: rebuilding the two sets
        // and the signature every frame per viewport scaled with the selection
        // size even while idle.
        let (interaction_selected, interaction_hover, interaction_sig) =
            self.cached_viewport_interaction_sets(show_interaction);
        // A cloud selected in another view is not lit in one that hides it.
        let lit = |set: Arc<rustc_hash::FxHashSet<Handle>>| {
            if concealed.iter().any(|handle| set.contains(handle)) {
                Arc::new(set.iter().copied().filter(|handle| !concealed.contains(handle)).collect())
            } else {
                set
            }
        };
        let (interaction_selected, interaction_hover) = (lit(interaction_selected), lit(interaction_hover));
        Some(ViewportData {
            instance_id,
            active: inst.active,
            model_tile: inst.tile_idx.is_some() && self.session.current_layout == "Model",
            content_viewport: !inst.paper_sheet
                && inst.tile_idx.is_none()
                && !inst.handle.is_null(),
            reuse_visibility_buffers: self.session.current_layout == "Model"
                && self
                    .tessellation
                    .geometry_deltas
                    .borrow()
                    .back()
                    .is_some_and(|delta| {
                        delta.epoch == self.epochs.geometry_epoch
                            && delta.visibility_only
                            && !delta.full
                    }),
            force_rasterize,
            full_mesh_detail: false,
            wires: Arc::downgrade(&all_wires),
            _wires_copy: (!self.is_resident_wire_set(&all_wires)).then(|| Arc::clone(&all_wires)),
            points,
            arena_base,
            clip_boundary_ndc,
            preview_wires,
            annotation_context_wires,
            selected_annotation_context_wires,
            preview_hatches,
            selection_hatches,
            halo_wires,
            face3d_wires,
            text_verts,
            preview_text_verts,
            // Only the depths this viewport draws with: a sheet's own objects,
            // or model content.
            draw_depth_generation: self.draw_depth_side_generation(inst.paper_sheet),
            draw_depths: Arc::downgrade(&draw_depths),
            mesh_orders: self.solid_draw_order(),
            _draw_depths_copy: None,
            hatches,
            wipeout_hatches,
            images,
            point_cloud_clip: if point_clouds.clouds.is_empty() {
                Vec::new()
            } else {
                // The view's own slice first: only so many planes clip.
                [look.planes.clone(), self.live_section_clip_planes()].concat()
            },
            point_clouds,
            point_cloud_light,
            meshes,
            background_image: display.background.image.clone(),
            environment_image: display.background.environment.clone(),
            live_map: show_interaction.then(|| self.map_in_view(inst, &uniforms)).flatten(),
            uniforms,
            view_dir: (inst.camera.rotation * glam::Vec3::NEG_Z).normalize_or(glam::Vec3::NEG_Z),
            cam_rotation: inst.camera.view_rotation_mat() * self.cube_mat(),
            compass_rotation: inst.camera.view_rotation_mat(),
            // Only the active viewport gets the hovered-region highlight.
            hover_region: if inst.active { hover_region } else { None },
            viewcube_opacity: self.view_state.viewcube_opacity.get(),
            // The cube shows only on the active viewport, and only while the
            // caller (the widget) says there is room for it beside the render
            // bar — so it hides adaptively when the viewport gets narrow.
            show_viewcube: inst.active && show_viewcube,
            fill_mode: self.session.document.header.fill_mode,
            view_wireframe,
            show_2d_solid_fills: flags.show_2d_solid_fills,
            draw_order_share: match inst.render_mode {
                document::entities::ViewportRenderMode::Wireframe3D => {
                    [crate::scene::pipeline::WIREFRAME_3D_DRAW_ORDER_SHARE, from_above]
                }
                document::entities::ViewportRenderMode::Wireframe2D => [1.0, 1.0],
                _ => [1.0, from_above],
            },
            mesh_fill: flags.mesh_fill,
            show_3d_edges: flags.show_3d_edges,
            // The wireframe styles show silhouettes by DISPSILH alone; the
            // style's silhouette edges apply to the shaded and hidden ones.
            display_silhouette: flags.hidden_line
                || self.session.document.header.display_silhouette
                || (!view_wireframe
                    && display.visual_style.as_ref().is_some_and(|style| {
                        style.silhouette_width > 0 && style.edges_visible()
                    })),
            hidden_line: flags.hidden_line,
            // VSOCCLUDEDEDGES, or the style's obscured edge flag (4).
            occluded_edges: flags.hidden_line
                && (self.display_settings.occluded_edges
                    || display
                        .visual_style
                        .as_ref()
                        .is_some_and(|style| style.edge_style & 4 != 0)),
            // Interaction LOD: suppress the costly hatch pass while the view is
            // actively moving; the scene-render cache holds the full-quality
            // (hatched) frame once it settles. Only applied to the on-screen
            // Model / paper content — the paper *sheet* keeps its fills.
            skip_hatch: self.hatch_lod_enabled() && navigating,
            navigating,
            lod_resting: !self.navigating_lod() && self.geometry_quiet(),
            // A floating viewport shows the page behind it unless it has a
            // background of its own.
            skip_background: inst.sheet_over
                || (!inst.paper_sheet
                    && self.session.current_layout != "Model"
                    && display.background.params[0] < 0.5),
            points_alone: false,
            geometry_epoch: self.epochs.geometry_epoch,
            frame_epoch: if !inst.paper_sheet && inst.tile_idx.is_none() && !inst.handle.is_null() {
                self.epochs.viewport_frame_epoch(inst.handle)
            } else {
                self.epochs.geometry_epoch
            },
            camera_generation: self.epochs.camera_generation,
            wire_content_id,
            wire_patch,
            selected_handles: interaction_selected,
            hover_handles: interaction_hover,
            selection_generation: self
                .session.selection_set.selection_generation
                .wrapping_mul(2)
                .wrapping_add(u64::from(!show_interaction)),
            hover_generation: self
                .highlights.hover_generation
                .wrapping_mul(2)
                .wrapping_add(u64::from(!show_interaction)),
            // Hover and selection are a halo composited from an overlay over
            // the cached frame: the objects keep their own look, and a hover
            // no longer rasterises the viewport again.
            separate_wire_highlights: true,
            selected_sig: interaction_sig,
            screen_rect,
        })
    }

    /// Update viewcube hover state from cursor position within `bounds`.
    ///
    /// The cube draws in the top-right of the *active model tile* (which fills
    /// the canvas when there is a single tile), so the hover hit-test maps the
    /// cursor into that tile's local space and uses the tile's dimensions.
    pub(in crate::scene) fn update_viewcube_state(
        &self,
        state: &mut CameraState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) {
        let pos = cursor.position_in(bounds);
        let cam_rotation = self.view_state.camera.borrow().view_rotation_mat() * self.cube_mat();
        if let Some(p) = pos {
            let tile = self.active_model_tile_bounds(bounds.width, bounds.height);
            state.hover_region = hover_id(
                p.x - tile.x,
                p.y - tile.y,
                tile.width,
                tile.height,
                cam_rotation,
                VIEWCUBE_PX,
            );
        } else {
            state.hover_region = None;
        }
    }

    pub(in crate::scene) fn viewcube_mouse_interaction(
        &self,
        state: &CameraState,
    ) -> mouse::Interaction {
        if state.hover_region.is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

// ── Linetype pattern helper ───────────────────────────────────────────────

/// Whether a wire belongs to a Face3D entity, by document handle lookup —
/// so no changes to WireModel are needed.
#[allow(dead_code)]
fn is_face3d_wire(w: &WireModel, document: &document::Document) -> bool {
    w.name
        .parse::<u64>()
        .ok()
        .and_then(|v| document.get_entity(Handle::new(v)))
        .map(|e| matches!(e, EntityType::Face3D(_)))
        .unwrap_or(false)
}

/// The visible edges of a 3D face as one run of points, a NaN point between
/// edges that do not join (a hidden edge, or a triangle's repeated corner).
fn face3d_edge_points(face: &document::entities::Face3D) -> Vec<[f64; 3]> {
    let corners = [
        face.first_corner,
        face.second_corner,
        face.third_corner,
        face.fourth_corner,
    ]
    .map(|corner| [corner.x, corner.y, corner.z]);
    let flags = &face.invisible_edges;
    let hidden = [
        flags.is_first_invisible(),
        flags.is_second_invisible(),
        flags.is_third_invisible(),
        flags.is_fourth_invisible(),
    ];
    let mut points: Vec<[f64; 3]> = Vec::with_capacity(8);
    for edge in 0..4 {
        let (from, to) = (corners[edge], corners[(edge + 1) % 4]);
        if hidden[edge] || from == to {
            continue;
        }
        if points.last() != Some(&from) {
            if !points.is_empty() {
                points.push([f64::NAN; 3]);
            }
            points.push(from);
        }
        points.push(to);
    }
    points
}

/// Partition a wire list into (face3d_wires, other_wires).
///
/// O(N) per geometry epoch — acceptable since it runs once per epoch.
#[allow(dead_code)]
fn split_face3d_wires(
    wires: &[WireModel],
    document: &document::Document,
) -> (Vec<WireModel>, Vec<WireModel>) {
    let face3d_handles: rustc_hash::FxHashSet<u64> = document
        .entities()
        .filter_map(|e| match e {
            EntityType::Face3D(f) => Some(f.common.handle.value()),
            _ => None,
        })
        .collect();
    split_face3d_wires_with_handles(wires, &face3d_handles)
}

/// Partition a wire list into (face3d_wires, other_wires) using pre-indexed Face3D handle values.
pub(in crate::scene) fn split_face3d_wires_with_handles(
    wires: &[WireModel],
    face3d_handles: &rustc_hash::FxHashSet<u64>,
) -> (Vec<WireModel>, Vec<WireModel>) {
    let (faces, others, _) = split_face3d_wires_with_slots(wires, face3d_handles);
    (faces, others)
}

fn split_face3d_wires_with_slots(
    wires: &[WireModel],
    face3d_handles: &rustc_hash::FxHashSet<u64>,
) -> (Vec<WireModel>, Vec<WireModel>, Vec<usize>) {
    let mut face3d = Vec::new();
    let mut others = Vec::with_capacity(wires.len());
    let mut face_slots = Vec::new();
    for (index, w) in wires.iter().enumerate() {
        let is_face = if face3d_handles.is_empty() {
            false
        } else {
            w.name
                .parse::<u64>()
                .ok()
                .is_some_and(|v| face3d_handles.contains(&v))
        };
        if is_face {
            face_slots.push(index);
            face3d.push(w.clone());
        } else {
            others.push(w.clone());
        }
    }
    (face3d, others, face_slots)
}

/// Apply a single resident edit to the cached non-face partition. The source
/// range determines the exact splice; its face positions give the corresponding
/// offset without scanning either the document or the complete wire set.
fn patch_face3d_split(
    previous: crate::scene::FaceWireSplit,
    source: &[WireModel],
    patch: &crate::scene::WireGpuPatch,
) -> Option<crate::scene::FaceWireSplit> {
    if patch.face_pass_changed || patch.rebuild_handle_index || patch.changes.len() != 1 {
        return None;
    }
    let [edit] = patch.index_edits.as_slice() else {
        return None;
    };
    let (faces, others, mut slots) = previous;
    let mut updated = others?;
    let old_end = edit.start.checked_add(edit.old_len)?;
    let new_end = edit.start.checked_add(edit.new_len)?;
    let previous_len = updated.len().checked_add(slots.len())?;
    if previous_len.checked_sub(edit.old_len)?.checked_add(edit.new_len)? != source.len()
        || old_end > previous_len
        || slots.partition_point(|&slot| slot < old_end) != slots.partition_point(|&slot| slot < edit.start)
    {
        return None;
    }
    let before = slots.partition_point(|&slot| slot < edit.start);
    let drawn_start = edit.start.checked_sub(before)?;
    let drawn_end = drawn_start.checked_add(edit.old_len)?;
    let new_run = source.get(edit.start..new_end)?;
    if drawn_end > updated.len() {
        return None;
    }
    // The old Arc may still be referenced by another viewport. Existing wire
    // geometry remains shared, while only the changed run is replaced.
    Arc::make_mut(&mut updated).splice(drawn_start..drawn_end, new_run.iter().cloned());
    if edit.old_len != edit.new_len && before < slots.len() {
        for slot in &mut Arc::make_mut(&mut slots)[before..] {
            *slot = (*slot - edit.old_len) + edit.new_len;
        }
    }
    Some((faces, Some(updated), slots))
}

// ── Layer-0 block inheritance (#221) ──────────────────────────────────────
// A block child on layer "0" with ByLayer properties inherits the block
// reference's *layer*; every other layer is "sticky" (keeps its own layer);
// ByBlock inherits the insert's own style; explicit properties always win.
#[cfg(test)]
mod layer0_inherit_tests {
    use super::*;
    use document::entities::Line;
    use document::tables::Layer;
    use document::types::{Color, Transparency};

    // ACI: 1 = red, 3 = green, 7 = white. Distinct, so the assertions below
    // can tell "inherited the insert layer" from "kept layer 0".
    fn doc() -> Document {
        let mut d = Document::new();
        let mut walls = Layer::new("Walls");
        walls.color = Color::Index(1); // red
        d.layers.add_or_replace(walls);
        let mut zero = Layer::new("0");
        zero.color = Color::Index(7); // white
        d.layers.add_or_replace(zero);
        let mut other = Layer::new("Other");
        other.color = Color::Index(3); // green
        d.layers.add_or_replace(other);
        d
    }

    fn child(layer: &str, color: Color) -> EntityType {
        let mut l = Line::new();
        l.common.layer = layer.to_string();
        l.common.color = color;
        EntityType::Line(l)
    }

    fn resolve(d: &Document, e: &EntityType, ins: [f32; 4]) -> [f32; 4] {
        // Insert sits on "Walls"; its layer style is the layer-0 target.
        let l0 = layer_render_style(d, "Walls");
        render_style_for_block_sub(d, e, ins, l0.pat_len, l0.pat, l0.lw_px, l0).0
    }

    #[test]
    fn layer0_bylayer_inherits_insert_layer() {
        let d = doc();
        let walls = layer_render_style(&d, "Walls").color;
        let zero = layer_render_style(&d, "0").color;
        let c = resolve(&d, &child("0", Color::ByLayer), walls);
        assert_eq!(
            &c[..3],
            &walls[..3],
            "layer-0 child must show the insert's layer (Walls)"
        );
        assert_ne!(
            &c[..3],
            &zero[..3],
            "layer-0 child must NOT show layer 0's own color"
        );
    }

    #[test]
    fn nonzero_layer_is_sticky() {
        let d = doc();
        let walls = layer_render_style(&d, "Walls").color;
        let other = layer_render_style(&d, "Other").color;
        let c = resolve(&d, &child("Other", Color::ByLayer), walls);
        assert_eq!(
            &c[..3],
            &other[..3],
            "a child on a normal layer keeps its own layer"
        );
    }

    #[test]
    fn byblock_inherits_insert_color() {
        let d = doc();
        let ins = [0.2, 0.4, 0.6, 1.0];
        let c = resolve(&d, &child("0", Color::ByBlock), ins);
        assert_eq!(&c[..3], &ins[..3], "ByBlock child uses the insert's color");
    }

    // A *top-level* (non-block-child) entity on layer 0 with ByLayer colour
    // resolves layer 0's own colour and follows it when the layer is recoloured.
    // Regression guard for the issue 231 layer-0 repaint path.
    #[test]
    fn toplevel_layer0_bylayer_follows_layer_color() {
        let mut d = doc();
        let e = child("0", Color::ByLayer);
        let before = render_style_for(&d, &e).0;
        if let Some(l) = d.layers.get_mut("0") {
            l.color = Color::Index(3); // recolour layer 0 -> green
        }
        let after = render_style_for(&d, &e).0;
        let green = tess_util::aci_to_rgba(&Color::Index(3));
        assert_eq!(
            &after[..3],
            &green[..3],
            "top-level layer-0 ByLayer must follow layer 0's colour"
        );
        assert_ne!(
            &before[..3],
            &after[..3],
            "colour must change after recolour"
        );
    }

    #[test]
    fn explicit_color_wins_even_on_layer0() {
        let d = doc();
        let walls = layer_render_style(&d, "Walls").color;
        let green = tess_util::aci_to_rgba(&Color::Index(3));
        let c = resolve(&d, &child("0", Color::Index(3)), walls);
        assert_eq!(
            &c[..3],
            &green[..3],
            "an explicit color must win even on layer 0"
        );
    }

    #[test]
    fn layer0_preserves_child_transparency() {
        let d = doc();
        let walls = layer_render_style(&d, "Walls").color;
        let mut l = Line::new();
        l.common.layer = "0".to_string();
        l.common.color = Color::ByLayer;
        l.common.transparency = Transparency::from_percent(0.5); // 50% transparent
        let c = resolve(&d, &EntityType::Line(l), walls);
        assert_eq!(&c[..3], &walls[..3], "RGB inherited from the insert layer");
        assert!(
            (c[3] - 0.5).abs() < 0.02,
            "child's own 50% transparency is kept, got {}",
            c[3]
        );
    }

    #[test]
    fn byblock_transparency_inherits_insert_alpha() {
        let d = doc();
        let mut entity = child("Other", Color::Index(3));
        entity.common_mut().transparency = Transparency::BY_BLOCK;
        let color = resolve(&d, &entity, [0.2, 0.4, 0.6, 0.25]);
        assert_eq!(color[3], 0.25);
    }

    #[test]
    fn explicit_opaque_does_not_inherit_alpha() {
        let d = doc();
        let mut entity = child("0", Color::ByLayer);
        entity.common_mut().transparency = Transparency::OPAQUE;
        let color = resolve(&d, &entity, [0.2, 0.4, 0.6, 0.25]);
        assert_eq!(color[3], 1.0);
    }

    /// A layout that displays plot styles and plots lineweights still draws
    /// hairlines while LWDISPLAY is off, as AutoCAD 2025 does on such a
    /// drawing; turning LWDISPLAY on shows the lineweights.
    #[test]
    fn displayed_plot_styles_do_not_turn_lineweights_on() {
        let mut scene = Scene::new();
        scene.set_current_layout("Layout1".into());
        let mut settings = scene.session.effective_plot_settings().expect("layout settings");
        settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
        settings.flags.show_plot_styles = true;
        settings.flags.print_lineweights = true;
        assert!(scene.set_layout_plot_settings("Layout1", &settings));

        scene.session.document.header.lineweight_display = false;
        assert!(!scene.session.lineweights_on_screen());
        scene.session.document.header.lineweight_display = true;
        assert!(scene.session.lineweights_on_screen());
    }

    #[test]
    fn styled_hatches_survive_only_camera_edits_with_compatible_inputs() {
        use crate::catalog::plot_style::{PlotStyleTable, MONOCHROME_PLOT_STYLE};
        let mut scene = Scene::new();
        scene.set_current_layout("Layout1".into());
        let mut settings = scene.session.effective_plot_settings().unwrap();
        settings.current_style_sheet = MONOCHROME_PLOT_STYLE.into();
        settings.flags.show_plot_styles = true;
        assert!(scene.set_layout_plot_settings("Layout1", &settings));
        let set_fill = |scene: &Scene, fill| {
            let mut table = PlotStyleTable::builtin(MONOCHROME_PLOT_STYLE).unwrap();
            for entry in table.aci_entries.iter_mut() {
                entry.fill_style = fill;
            }
            scene.invalidate_display_plot_style();
            scene.memos.display_plot_style_cache.borrow_mut().insert(
                ("Layout1".into(), MONOCHROME_PLOT_STYLE.to_ascii_lowercase()),
                Some(Arc::new(table)),
            );
        };
        let mut vp = document::entities::Viewport::new();
        vp.width = 120.0;
        vp.height = 80.0;
        vp.view_height = 40.0;
        let handle = scene.add_entity(EntityType::Viewport(Box::new(vp)));
        scene.session.active_viewport = Some(handle);
        let mut hatch = scene.paper_sheet_fill().unwrap();
        hatch.aci = 1;
        let source = Arc::new(vec![hatch]);
        set_fill(&scene, 0);
        let draw = |scene: &Scene, scale| scene.display_styled_hatches(Arc::clone(&source), None, scale);
        let first = draw(&scene, 1.0);
        let epoch = scene.epochs.geometry_epoch;
        scene.pan_active_viewport(12.0, -4.0, Rectangle::with_size(Size::new(800.0, 600.0)));
        assert_ne!(scene.epochs.geometry_epoch, epoch);
        assert!(Arc::ptr_eq(&first, &draw(&scene, 1.0)));
        scene.zoom_active_viewport(1.0, None);
        assert!(Arc::ptr_eq(&first, &draw(&scene, 2.0)));
        let replaced = scene.display_styled_hatches(Arc::new(source.as_ref().clone()), None, 2.0);
        assert!(!Arc::ptr_eq(&first, &replaced));
        let extra = scene.display_styled_hatches(Arc::clone(&source), Some(&source), 2.0);
        assert_eq!(extra.len(), 2);
        scene.bump_geometry();
        assert!(!Arc::ptr_eq(&first, &draw(&scene, 2.0)));

        set_fill(&scene, 65);
        let patterned = draw(&scene, 1.0);
        let scaled = draw(&scene, 2.0);
        assert!(!Arc::ptr_eq(&patterned, &scaled));
        assert_eq!(patterned[0].scale, 1.0);
        assert_eq!(scaled[0].scale, 2.0);
    }

    /// Displayed plot styles recolour a repeated block's stubbed copies too,
    /// not only its first copy. (#2030)
    #[test]
    fn display_plot_style_reaches_stubbed_block_copies() {
        use crate::scene::model::instance_model::{expand_stubs, stub_wire, RenderInstance};
        let mut scene = Scene::new();
        scene.set_current_layout("Layout1".into());
        let mut settings = scene.session.effective_plot_settings().expect("layout settings");
        settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
        settings.flags.show_plot_styles = true;
        assert!(scene.set_layout_plot_settings("Layout1", &settings));
        let magenta = [1.0, 0.0, 1.0, 1.0];
        let points = vec![[0.0; 3], [1.0, 0.0, 0.0]];
        let mut copy = WireModel::solid("1".into(), points, magenta, false);
        copy.aci = 6;
        copy.render_instance = Some(Box::new(RenderInstance {
            source_id: 1,
            translation: [0.0; 3],
        }));
        let mut stub = stub_wire(
            Arc::new(vec![copy]),
            [0.0, 0.0, 1.0, 0.0],
            [5.0, 0.0, 0.0],
            0.0,
        );
        stub.name = "1".into();
        let (styled, _) = scene.display_styled_wires(Arc::new(vec![stub]), 1);
        let styled = expand_stubs(&styled);
        assert_eq!(styled.len(), 1);
        assert_eq!(styled[0].color[..3], [0.0; 3]);
    }

    /// Displayed plot styles recolour a block's prototype once: its copies
    /// stay stubs that all point at one recoloured prototype, instead of
    /// each copy being expanded into wires of its own.
    #[test]
    fn display_plot_style_keeps_block_copies_as_stubs_of_one_prototype() {
        use crate::scene::model::instance_model::{expand_stubs, stub_wire, RenderInstance};
        let mut scene = Scene::new();
        scene.set_current_layout("Layout1".into());
        let mut settings = scene.session.effective_plot_settings().expect("layout settings");
        settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
        settings.flags.show_plot_styles = true;
        assert!(scene.set_layout_plot_settings("Layout1", &settings));
        let mut member = WireModel::solid("1".into(), vec![[0.0; 3], [1.0, 0.0, 0.0]], [1.0, 0.0, 1.0, 1.0], false);
        member.aci = 6;
        member.render_instance = Some(Box::new(RenderInstance { source_id: 1, translation: [0.0; 3] }));
        let prototype = Arc::new(vec![member]);
        let copies: Vec<WireModel> = (1..=3)
            .map(|index| {
                let mut copy = stub_wire(Arc::clone(&prototype), [0.0, 0.0, 1.0, 0.0], [5.0 * f64::from(index), 0.0, 0.0], 0.0);
                copy.name = "1".into();
                copy
            })
            .collect();
        let (styled, _) = scene.display_styled_wires(Arc::new(copies), 1);
        assert_eq!(styled.len(), 3, "the copies are not expanded");
        let prototypes: Vec<_> = styled
            .iter()
            .map(|wire| Arc::as_ptr(&wire.stub().expect("each copy stays a stub").prototype))
            .collect();
        assert!(prototypes.iter().all(|p| *p == prototypes[0]), "one recoloured prototype for every copy");
        assert_ne!(prototypes[0], Arc::as_ptr(&prototype), "the drawing's own prototype is left as it is");
        assert_eq!(prototype[0].color[..3], [1.0, 0.0, 1.0], "the source keeps its magenta");
        for wire in expand_stubs(&styled).iter() {
            assert_eq!(wire.color[..3], [0.0; 3], "every copy draws black");
        }
    }

    /// A displayed plot style's lineweights under a screen pixel stay apart:
    /// the layout scales them by its pixels per millimetre, so 0.05 mm must
    /// not leave here as wide as 0.25 mm. (#3470)
    #[test]
    fn display_plot_style_keeps_lineweights_under_a_pixel() {
        use crate::catalog::plot_style::{register_session_table, PlotStyleTable, LW_TABLE};
        let index = |mm: f32| {
            LW_TABLE
                .iter()
                .position(|weight| (weight - mm).abs() < 1e-6)
                .expect("standard lineweight") as u8
                + 1 // the style number of entry N is N + 1
        };
        let mut table = PlotStyleTable::builtin(crate::catalog::plot_style::MONOCHROME_PLOT_STYLE)
            .expect("built-in table");
        table.name = "issue-3470-lineweights.ctb".into();
        table.lineweights = LW_TABLE.to_vec();
        for (aci, mm) in [(1usize, 0.05), (2, 0.15), (3, 0.25)] {
            table.aci_entries[aci].lineweight = index(mm);
        }
        register_session_table(
            "issue-3470-lineweights.ctb",
            Arc::new(table.to_bytes().expect("encode the table")),
        );

        let mut scene = Scene::new();
        scene.set_current_layout("Layout1".into());
        let mut settings = scene.session.effective_plot_settings().expect("layout settings");
        settings.current_style_sheet = "issue-3470-lineweights.ctb".into();
        settings.flags.show_plot_styles = true;
        assert!(scene.set_layout_plot_settings("Layout1", &settings));
        let wires: Vec<WireModel> = (1..=3)
            .map(|aci| {
                let points = vec![[0.0, aci as f32, 0.0], [10.0, aci as f32, 0.0]];
                let mut wire = WireModel::solid(aci.to_string(), points, [1.0; 4], false);
                wire.aci = aci;
                wire
            })
            .collect();
        let (styled, _) = scene.display_styled_wires(Arc::new(wires), 1);
        let widths: Vec<f32> = styled.iter().map(|wire| wire.line_weight_px).collect();
        let expected: Vec<f32> = [0.05f32, 0.15, 0.25].iter().map(|mm| mm * MM_TO_PX).collect();
        for (width, want) in widths.iter().zip(&expected) {
            assert!(
                (width - want).abs() < 1e-4,
                "plot style lineweights 0.05 / 0.15 / 0.25 mm display as {widths:?} px, \
                 expected {expected:?} px"
            );
        }
    }

    #[test]
    fn render_environment_caching_and_face3d_fast_path() {
        let mut scene = Scene::new();
        assert!(!scene.has_face3d());

        scene.add_entity(EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 10.0, 0.0),
        )));
        assert!(!scene.has_face3d());

        let mut bg = ViewportBackgroundSettings::canvas([0.1, 0.1, 0.1, 1.0]);
        scene.apply_document_render_environment(&mut bg);
        assert!(scene.caches.document_render_env_cache.borrow().is_some());

        let (epoch, len, _) = scene.caches.document_render_env_cache.borrow().clone().unwrap();
        assert_eq!(epoch, scene.epochs.geometry_epoch);
        assert_eq!(len, scene.session.document.objects.len());

        let mut bg2 = ViewportBackgroundSettings::canvas([0.2, 0.2, 0.2, 1.0]);
        scene.apply_document_render_environment(&mut bg2);
        assert_eq!(bg.fog_params, bg2.fog_params);

        // Test multiple Face3D additions and removals
        let face1 = document::entities::Face3D::new(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 10.0, 0.0),
            document::types::Vector3::new(0.0, 10.0, 0.0),
        );
        let face2 = document::entities::Face3D::new(
            document::types::Vector3::new(10.0, 0.0, 0.0),
            document::types::Vector3::new(20.0, 0.0, 0.0),
            document::types::Vector3::new(20.0, 10.0, 0.0),
            document::types::Vector3::new(10.0, 10.0, 0.0),
        );
        let fh1 = scene.add_entity(EntityType::Face3D(Box::new(face1)));
        assert!(scene.has_face3d());
        let fh2 = scene.add_entity(EntityType::Face3D(Box::new(face2)));
        assert!(scene.has_face3d());

        // Removing 1 of 2 faces must leave has_face3d() true!
        scene.session.document.remove_entity(fh1);
        scene.bump_entities(&[(fh1, crate::scene::ChangeKind::Removed)]);
        assert!(
            scene.has_face3d(),
            "has_face3d must remain true while fh2 still exists"
        );

        // Removing the 2nd face must update has_face3d() to false.
        scene.session.document.remove_entity(fh2);
        scene.bump_entities(&[(fh2, crate::scene::ChangeKind::Removed)]);
        assert!(
            !scene.has_face3d(),
            "has_face3d must become false when all Face3Ds are removed"
        );

        // bump_geometry_no_blocks must also invalidate has_face3d
        let fh3 = scene.add_entity(EntityType::Face3D(Box::new(document::entities::Face3D::new(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(1.0, 1.0, 1.0),
            document::types::Vector3::new(2.0, 2.0, 2.0),
            document::types::Vector3::new(3.0, 3.0, 3.0),
        ))));
        assert!(scene.has_face3d());
        scene.session.document.remove_entity(fh3);
        scene.bump_geometry_no_blocks();
        assert!(
            !scene.has_face3d(),
            "bump_geometry_no_blocks must invalidate has_face3d"
        );
    }

    #[test]
    fn split_face3d_wires_correctness_and_parity() {
        let mut doc = document::Document::new();
        let face = document::entities::Face3D::new(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 10.0, 0.0),
            document::types::Vector3::new(0.0, 10.0, 0.0),
        );
        let face_h = doc.add_entity(EntityType::Face3D(Box::new(face))).unwrap();

        let line = document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(5.0, 5.0, 0.0),
        );
        let line_h = doc.add_entity(EntityType::Line(line)).unwrap();

        let mut w_face = WireModel::default();
        w_face.name = face_h.value().to_string().into();

        let mut w_line = WireModel::default();
        w_line.name = line_h.value().to_string().into();

        let mut w_other = WireModel::default();
        w_other.name = "grid_wire".to_string().into();

        let wires = vec![w_face.clone(), w_line.clone(), w_other.clone()];

        // Compare legacy split_face3d_wires with optimized split_face3d_wires_with_handles
        let (f1, o1) = split_face3d_wires(&wires, &doc);

        let face3d_handles: rustc_hash::FxHashSet<u64> = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Face3D(f) => Some(f.common.handle.value()),
                _ => None,
            })
            .collect();
        let (f2, o2) = split_face3d_wires_with_handles(&wires, &face3d_handles);

        assert_eq!(f1.len(), 1);
        assert_eq!(f2.len(), 1);
        assert_eq!(f1[0].name, face_h.value().to_string());
        assert_eq!(f2[0].name, face_h.value().to_string());

        assert_eq!(o1.len(), 2);
        assert_eq!(o2.len(), 2);
        assert_eq!(o1[0].name, line_h.value().to_string());
        assert_eq!(o2[0].name, line_h.value().to_string());
        assert_eq!(o1[1].name, "grid_wire");
        assert_eq!(o2[1].name, "grid_wire");

        // When no Face3D handles exist, split_face3d_wires_with_handles returns empty face3d
        let empty_set = rustc_hash::FxHashSet::default();
        let (f_empty, o_empty) = split_face3d_wires_with_handles(&wires, &empty_set);
        assert!(f_empty.is_empty());
        assert_eq!(o_empty.len(), wires.len());
    }

    #[test]
    fn face3d_split_patch_matches_full_partition_after_line_insert() {
        use crate::scene::{ChangeKind, WireGpuPatch, WireIndexEdit};
        let make_wire = |name: &str| WireModel { name: name.to_string().into(), ..Default::default() };
        let mut source = vec![make_wire("1"), make_wire("2"), make_wire("grid")];
        let face_handles = rustc_hash::FxHashSet::from_iter([2]);
        let (faces, others, slots) = split_face3d_wires_with_slots(&source, &face_handles);
        let previous = (Arc::new(faces), Some(Arc::new(others)), Arc::new(slots));
        let old_faces = Arc::clone(&previous.0);
        source.insert(1, make_wire("3"));
        let handle = Handle::new(3);
        let patch = WireGpuPatch {
            preserve_hidden: false,
            changes: Arc::new(vec![(handle, ChangeKind::Added)]),
            runs: Arc::new(Default::default()),
            index_edits: Arc::new(vec![WireIndexEdit {
                handle, start: 1, old_len: 0, new_len: 1, visible: true,
            }]),
            new_handles_are_suffix: true,
            face_pass_changed: false,
            text_pass_changed: false,
            rebuild_handle_index: false,
        };
        let (faces, others, slots) = patch_face3d_split(previous, &source, &patch).unwrap();
        let (full_faces, full_others, full_slots) = split_face3d_wires_with_slots(&source, &face_handles);
        let names = |wires: &[WireModel]| wires.iter().map(|w| w.name.to_string()).collect::<Vec<_>>();
        assert!(Arc::ptr_eq(&faces, &old_faces));
        assert_eq!(names(&faces), names(&full_faces));
        assert_eq!(names(&others.unwrap()), names(&full_others));
        assert_eq!(*slots, full_slots);
    }

    #[test]
    fn backgrounds_and_light_files_on_a_server_wait_until_it_is_allowed() {
        let folder = tempfile::tempdir().unwrap();
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        picture.save(folder.path().join("a.png")).unwrap();
        std::fs::write(
            folder.path().join("a.ies"),
            "IESNA:LM-63-1995\nTILT=NONE\n1 1000 1 3 1 1 1 0 0 0\n1 1 1\n0 45 90\n0\n900 500 10\n",
        )
        .unwrap();
        let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
            return;
        };
        let (image, light) = (share.path("a.png"), share.path("a.ies"));
        let scene = Scene::new();
        assert!(scene.resolve_background_image_uncached(&image).is_none());
        assert!(scene.photometric_web_profile(&light).is_none());
        share.allow();
        assert!(scene.resolve_background_image_uncached(&image).is_some());
        assert!(scene.photometric_web_profile(&light).is_some());
    }

    #[test]
    fn background_image_cache_correctness() {
        let scene = Scene::new();
        // Empty reference returns None immediately without caching
        assert!(scene.background_image("").is_none());
        assert!(scene.background_image("   ").is_none());
        assert!(scene.memos.background_image_cache.borrow().is_empty());

        // Non-existent file returns None and is cached to avoid repeated disk checks
        let missing = "non_existent_background_image_test_file.png";
        assert!(scene.background_image(missing).is_none());
        assert!(scene.memos.background_image_cache.borrow().contains_key(missing));
        assert!(scene
            .memos.background_image_cache
            .borrow()
            .get(missing)
            .unwrap()
            .is_none());

        // Second call hits cache
        assert!(scene.background_image(missing).is_none());

        // Invalidation clears background image cache
        scene.invalidate_render_environment_cache();
        assert!(scene.memos.background_image_cache.borrow().is_empty());
    }

    #[test]
    fn render_environment_objects_cache_and_apply() {
        let mut scene = Scene::new();

        let mut renv = document::objects::RenderEnvironment::default();
        renv.fog_enabled = true;
        renv.fog_color = [100, 150, 200];
        renv.fog_background_enabled = true;
        renv.fog_density_near = 25.0;
        renv.fog_density_far = 75.0;
        renv.fog_distance_near = 10.0;
        renv.fog_distance_far = 100.0;

        let handle = Handle::new(42);
        scene.session.document.objects.insert(
            handle,
            document::objects::ObjectType::ClassObject(document::objects::ClassObject::new(
                document::objects::ClassObjectData::RenderEnvironment(renv),
            )),
        );
        scene.caches.object_data_cache = crate::entities::object_data::build_cache(&scene.session.document);
        assert_eq!(
            crate::entities::object_data::render_environments(&scene.caches.object_data_cache),
            &[handle]
        );

        let mut bg = ViewportBackgroundSettings::canvas([0.0, 0.0, 0.0, 1.0]);
        scene.apply_document_render_environment(&mut bg);

        // Fog color correctly converted to 0..1
        assert!((bg.fog_color[0] - 100.0 / 255.0).abs() < 1e-5);
        assert!((bg.fog_color[1] - 150.0 / 255.0).abs() < 1e-5);
        assert!((bg.fog_color[2] - 200.0 / 255.0).abs() < 1e-5);
        assert_eq!(bg.fog_color[3], 1.0);

        // Fog params
        assert_eq!(bg.fog_params[0], 1.0); // fog enabled
        assert_eq!(bg.fog_params[1], 1.0); // fog background enabled
        assert!((bg.fog_params[2] - 0.25).abs() < 1e-5); // near density 25% -> 0.25
        assert!((bg.fog_params[3] - 0.75).abs() < 1e-5); // far density 75% -> 0.75

        // Fog distances
        assert_eq!(bg.fog_distances[0], 10.0);
        assert_eq!(bg.fog_distances[1], 100.0);

        // Cache must be populated
        assert!(scene.caches.document_render_env_cache.borrow().is_some());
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

/// The edges of a solid in its own coordinates: the two ends of each pair,
/// one after the other.
fn local_edge_points(edges: &[[f32; 3]], edges_low: &[[f32; 3]]) -> Vec<[f64; 3]> {
    let mut points = Vec::with_capacity(edges.len());
    for pair_start in (0..edges.len().saturating_sub(1)).step_by(2) {
        for index in [pair_start, pair_start + 1] {
            let high = edges[index];
            let low = edges_low.get(index).copied().unwrap_or([0.0; 3]);
            points.push([
                high[0] as f64 + low[0] as f64,
                high[1] as f64 + low[1] as f64,
                high[2] as f64 + low[2] as f64,
            ]);
        }
    }
    points
}

/// The edge outline of a highlighted solid: its edge pairs as one line broken
/// between pairs, placed by `transform` when the solid is a block's.
fn placed_edge_points(
    pairs: &[[f64; 3]],
    transform: Option<&document::types::Transform>,
) -> Vec<[f64; 3]> {
    let mut points = Vec::with_capacity(pairs.len() / 2 * 3);
    for pair in pairs.chunks_exact(2) {
        for local in pair {
            let local = document::types::Vector3::new(local[0], local[1], local[2]);
            let world = transform.map_or(local, |transform| transform.apply(local));
            points.push([world.x, world.y, world.z]);
        }
        points.push([f64::NAN; 3]);
    }
    points
}

/// What the outlines of one build share: the step of the view's scale they
/// are built for, and the edges of each solid geometry as thinned for a step
/// (see [`crate::scene::outline_detail`]).
struct OutlineDetail {
    step: Option<i32>,
    edges: rustc_hash::FxHashMap<(usize, Option<i32>), Arc<Vec<[f64; 3]>>>,
}

impl OutlineDetail {
    fn new(step: Option<i32>) -> Self {
        Self {
            step,
            edges: rustc_hash::FxHashMap::default(),
        }
    }

    /// The step of the scale `set` shows at: the view's, and what its
    /// reference stretches it by. `None` outlines it in full.
    fn step_of(&self, set: &crate::scene::model::mesh_model::MeshLodSet) -> Option<i32> {
        let step = self.step?;
        // The longest a unit of the solid gets where the reference places it.
        let stretch = set.instance_transform.as_ref().map_or(1.0, |transform| {
            let m = &transform.matrix.m;
            (0..3)
                .map(|column| (0..3).map(|row| m[row][column].powi(2)).sum::<f64>())
                .fold(0.0, f64::max)
                .sqrt()
        });
        Some(step + crate::scene::outline_detail::step(stretch)?)
    }

    /// The edges of `set` for the scale of `step`, in its own coordinates.
    /// References of one block share their edges, and so the answer.
    fn edges(
        &mut self,
        set: &crate::scene::model::mesh_model::MeshLodSet,
        step: Option<i32>,
    ) -> Arc<Vec<[f64; 3]>> {
        let (edges, edges_low) = set.outline_edges();
        let key = (edges.as_ptr() as usize, step);
        if let Some(found) = self.edges.get(&key) {
            return Arc::clone(found);
        }
        let whole = local_edge_points(edges, edges_low);
        let shown = Arc::new(match step {
            Some(step) => crate::scene::outline_detail::simplified(
                &whole,
                crate::scene::outline_detail::tolerance(step),
            ),
            None => whole,
        });
        self.edges.insert(key, Arc::clone(&shown));
        shown
    }
}

fn edge_outline(name: String, points: Vec<[f64; 3]>, tint: [f32; 4], selected: bool) -> WireModel {
    let mut wire = WireModel::solid_f64(name, points, tint, selected);
    wire.line_weight_px = 2.0;
    wire
}

/// The edge outline of a solid that a block reference only moves: the block's
/// own outline, built once for every reference that shares its geometry, and
/// a stub that moves it. The GPU draws such stubs as instances of the one
/// outline, as it draws the references themselves, instead of each reference
/// carrying a copy of every edge point (#1872). A reference that turns,
/// scales or mirrors the solid gives the stub that turn as well. `None` when
/// the solid is not a block's, or its transform is not a placement.
fn moved_edge_outline(
    set: &crate::scene::model::mesh_model::MeshLodSet,
    prototypes: &mut rustc_hash::FxHashMap<(usize, bool, Option<i32>), Arc<Vec<WireModel>>>,
    detail: &mut OutlineDetail,
    level: Option<i32>,
    name: &str,
    tint: [f32; 4],
    selected: bool,
) -> Option<WireModel> {
    let source = set.instance_source.as_ref()?;
    let (delta, linear) = placement(set.instance_transform.as_ref()?)?;
    if set.outline_edges().0.len() < 2 {
        return None;
    }
    let prototype = prototypes
        // The tint follows `selected`, so a hovered and a selected
        // reference of one block each get their own shape; so does each
        // step of scale.
        .entry((Arc::as_ptr(source) as usize, selected, level))
        .or_insert_with(|| {
            let points = placed_edge_points(&detail.edges(set, level), None);
            let mut outline = edge_outline(name.to_string(), points, tint, selected);
            outline.render_instance = Some(Box::new(crate::scene::model::instance_model::RenderInstance {
                source_id: crate::scene::model::instance_model::next_source_id(),
                translation: [0.0; 3],
            }));
            Arc::new(vec![outline])
        });
    let mut stub = WireModel::solid_f64(name.to_string(), Vec::new(), tint, selected);
    stub.line_weight_px = 2.0;
    stub.set_stub(Some(Arc::new(
        crate::scene::model::instance_model::InstanceStub {
            prototype: Arc::clone(prototype),
            delta,
            depth_delta: 0.0,
            linear,
        },
    )));
    Some(stub)
}

/// The move of a placement transform and its turn (scale, mirror) as rows,
/// `None` for a plain move. `None` altogether for a projection or a transform
/// that flattens.
fn placement(transform: &document::types::Transform) -> Option<([f64; 3], Option<[[f64; 3]; 3]>)> {
    let m = &transform.matrix.m;
    if m[3] != [0.0, 0.0, 0.0, 1.0] {
        return None;
    }
    let delta = [m[0][3], m[1][3], m[2][3]];
    let rows: [[f64; 3]; 3] =
        std::array::from_fn(|row| std::array::from_fn(|column| m[row][column]));
    if !delta.iter().chain(rows.iter().flatten()).all(|value| value.is_finite()) {
        return None;
    }
    let identity = (0..3).all(|row| {
        (0..3).all(|column| {
            let expected = if row == column { 1.0 } else { 0.0 };
            (rows[row][column] - expected).abs() <= 1e-12
        })
    });
    if identity {
        return Some((delta, None));
    }
    let determinant = glam::DMat3::from_cols_array_2d(&rows).determinant();
    (determinant.abs() > 1e-18).then_some((delta, Some(rows)))
}

/// `inners[slot]` to update, and the slot whose wire arena it draws when that
/// is another one.
fn slot_and_owner(
    inners: &mut [crate::scene::pipeline::Pipeline],
    slot: usize,
    owner: Option<usize>,
) -> (&mut crate::scene::pipeline::Pipeline, Option<&crate::scene::pipeline::Pipeline>) {
    match owner {
        Some(owner) if owner < slot => {
            let (head, tail) = inners.split_at_mut(slot);
            (&mut tail[0], Some(&head[owner]))
        }
        Some(owner) if owner > slot => {
            let (head, tail) = inners.split_at_mut(owner);
            (&mut head[slot], Some(&tail[0]))
        }
        _ => (&mut inners[slot], None),
    }
}

/// The key of a copy of the shared base's block, circle and ellipse
/// placements with the objects of `hidden_sig` left out: the base and those
/// objects alone set it, not the scale of the view drawing it.
fn hidden_placements_key(arena_content: u64, depth_generation: u64, hidden_sig: u64) -> u64 {
    arena_content ^ depth_generation.rotate_left(7) ^ 0xBA5E_0000 ^ hidden_sig.rotate_left(29) ^ 0xF00D_0000_0000
}

/// What a viewport's culls and level-of-detail passes depend on of its
/// camera: the projection it draws with. Panning a sheet moves the sheet's
/// camera (and the camera generation) but not the view of a viewport on it,
/// so the viewports keep their culled ranges instead of each scanning every
/// entity again on every pan step.
fn camera_view_key(vp: &ViewportData) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    vp.uniforms.view_rot.to_cols_array().map(f32::to_bits).hash(&mut h);
    vp.uniforms.eye_high.map(f32::to_bits).hash(&mut h);
    vp.uniforms.eye_low.map(f32::to_bits).hash(&mut h);
    h.finish()
}

impl Scene {
    /// The shared base a view's wire arena draws and the overlay of the wires
    /// only it shows: `None` for a view whose set is the base itself, or one
    /// filtered past it (frozen layers, layer overrides). `clouds` are the
    /// point clouds a Model view hides, whose frames the base holds.
    fn view_arena_base(
        &self,
        inst: &crate::scene::ViewportInstance,
        all_wires: &Arc<Vec<WireModel>>,
        view_content: u64,
        frozen: &rustc_hash::FxHashSet<Handle>,
        clouds: &rustc_hash::FxHashSet<Handle>,
        restyle_overlay: bool,
    ) -> Option<ArenaBase> {
        // Model tiles normally draw their complete resident set directly.
        // On a large plan the faded XREFs can account for almost all wires.
        // They benefit from the same bounded overlay as a sheet viewport.
        const LARGE_OVERLAY: usize = 8192;
        let plan = (all_wires.len() >= LARGE_OVERLAY)
            .then(|| OverlayWindow::for_view(inst))
            .flatten();
        if inst.tile_idx.is_some() {
            if self.block_edit.block_edit_block.is_some() {
                return None;
            }
            if self.session.current_layout == "Model"
                && (plan.is_none()
                    || self.display_settings.display_options.xref == 0
                    || !self.session.document.block_records.iter().any(|record| {
                        record.flags.is_xref || record.flags.is_xref_overlay
                    }))
            {
                return None;
            }
        }
        // A REFEDIT tile already has the complete, styled model. A sheet
        // still needs the index for its viewport-specific layer overrides.
        let edit = inst.tile_idx.is_some()
            && clouds.is_empty()
            && self.session.current_layout == "Model"
            && self.session.visibility.refedit_keep.is_some()
            && self.session.visibility.refedit_hidden.is_some();
        let (base, gen, reached) = if edit {
            self.refedit_model_base(all_wires, view_content)
        } else {
            // First: it rebuilds a dropped dependency index the hidden set needs.
            // The base's plain points stay out of it: a view draws the ones of its
            // own set, which the frozen layers and overrides have been applied to.
            let (WireSet { wires: base, .. }, gen, reached) = self.model_base_wires(None)?;
            // A view whose set is left unstyled is compared with the unstyled
            // base: a view that draws the base itself needs no overlay.
            if restyle_overlay && (gen == view_content || Arc::ptr_eq(&base, all_wires)) {
                return None;
            }
            // A sheet that displays its plot styles recolours what its views draw:
            // the base too, once for every view.
            let (base, gen) = self.display_styled_wires(base, gen);
            (base, gen, reached)
        };
        let mut frozen_view = None;
        if !clouds.is_empty() {
            frozen_view = Some(self.frozen_view_hidden(clouds, &[])?);
        }
        if inst.tile_idx.is_none() {
            let viewport = (!inst.handle.is_null()).then_some(inst.handle)?;
            let restyled = if self.viewport_style_key(Some(viewport)) != 0 {
                self.viewport_restyled_layers(viewport)
            } else {
                Vec::new()
            };
            if !frozen.is_empty() || !restyled.is_empty() {
                frozen_view = Some(self.frozen_view_hidden(frozen, &restyled)?);
            }
        }
        let content_id = gen;
        if content_id == view_content || Arc::ptr_eq(&base, all_wires) {
            return None;
        }
        // The arena draws no 3DFACE (the face pass does): split the base as
        // the view's own set is, once per base content.
        let (base, face_split) = if self.has_face3d() {
            let cached = self.caches.split_cache.borrow().get(&gen).cloned();
            let others = match cached {
                Some((_, others, _)) => others,
                None => {
                    let face3d_handles: rustc_hash::FxHashSet<u64> = self
                        .session
                        .document
                        .entities()
                        .filter_map(|entity| match entity {
                            EntityType::Face3D(face) => Some(face.common.handle.value()),
                            _ => None,
                        })
                        .collect();
                    let split = base.iter().any(|wire| {
                        wire.name.parse::<u64>().ok().is_some_and(|value| face3d_handles.contains(&value))
                    });
                    let (faces, others, slots) = if split {
                        let (faces, others, slots) = split_face3d_wires_with_slots(&base, &face3d_handles);
                        (Arc::new(faces), Some(Arc::new(others)), Arc::new(slots))
                    } else {
                        (Arc::new(Vec::new()), None, Arc::new(Vec::new()))
                    };
                    let mut cache = self.caches.split_cache.borrow_mut();
                    if cache.len() > self.frame_wire_set_count() + 1 {
                        cache.clear();
                    }
                    cache.insert(gen, (faces, others.clone(), slots));
                    others
                }
            };
            match others {
                Some(others) => (others, true),
                None => (base, false),
            }
        } else {
            (base, false)
        };
        // A reference reached only through members whose complex linetype is
        // walked stays in the base without those walks: each view draws them
        // at its own scale, from its overlay, and not the whole reference.
        let (base, walks_cut) = self.base_without_walks(base, gen, face_split);
        // Split, the arena's set is a copy: its index is rebuilt, not patched.
        let patch = self
            .model_wire_patch_for(gen)
            .map(|(previous, patch)| match (face_split, walks_cut) {
                (_, true) => (previous, patch.for_base_without_walks()),
                (true, false) => (previous, patch.for_derived_set()),
                (false, false) => (previous, patch),
            });
        let depth = self.draw_depth_side_generation(false);
        let hidden_sig = frozen_view.as_ref().map_or(0, |(_, _, sig)| *sig);
        // Hashed, not mixed by hand: content ids are small counters, and the
        // low bit that keeps the id from 0 (no overlay) made two of them, one
        // odd and the even one below, the same id. The viewports of those
        // two sets then drew each other's walked linetypes from the cache.
        let overlay_id = {
            use std::hash::{Hash, Hasher};
            let mut hasher = rustc_hash::FxHasher::default();
            (view_content, content_id, depth, hidden_sig).hash(&mut hasher);
            hasher.finish() | 1
        };
        let changed = frozen_view.as_ref().map(|(_, changed, _)| Arc::clone(changed));
        let visible = plan.filter(|_| all_wires.len().saturating_sub(base.len()) >= LARGE_OVERLAY);
        let key = (overlay_id, visible.map(|_| self.instance_id_for(inst)));
        let interactive = !edit && !self.view_state.picture.get() && !Scene::low_memory_viewing();
        let styled = restyle_overlay && self.display_plot_style().is_some();
        let mut preview = None;
        let (overlay_id, overlay, overlay_parts, keep_motion) = {
            let mut cache = self.caches.overlay_cache.borrow_mut();
            if cache.len() > self.frame_wire_set_count() + 4 && !cache.contains_key(&key) {
                cache.clear();
            }
            let retain_style = interactive && styled && inst.active && visible.is_some();
            let styled_set = std::cell::OnceCell::new();
            if retain_style {
                // A sheet may have dozens of views. Keep at most one
                // styled order, scoped to this exact overlay generation.
                for (id, held) in cache.iter_mut() {
                    if let Some(set) = held.active_style.take() {
                        if *id == key {
                            let _ = styled_set.set(set);
                        }
                    }
                }
            }
            let entry = cache.entry(key);
            let included = |wire: &WireModel| {
                wire.follows_scale()
                    || Scene::handle_from_wire_name(&wire.name).is_some_and(|handle| {
                        reached.contains(&handle)
                            || changed.as_ref().is_some_and(|changed| changed.contains(&handle))
                    })
            };
            // On sheets showing plot styles, use exactly the styled model
            // that a full rebuild would see. The active view can first need
            // it after the sheet was drawn, without a window miss.
            let styled_source = || styled_set.get_or_init(|| {
                let wires = Arc::new(self.display_styled_overlay(
                    all_wires.iter().filter(|w| included(w)).cloned().collect(),
                ));
                let slots = Arc::new(self.overlay_order(&wires, |_| true));
                (wires, slots)
            });
            let rebuild = |miss: Option<(&str, usize)>,
                           previous: Option<WindowOrder>,
                           mut motion: plan_motion::Motion| {
                let expanded_from = miss.and_then(|(reason, count)| (reason == "expand").then_some(count));
                let window = visible.map(|v| motion.detail_window(v, expanded_from, all_wires.len()));
                let mut prepared = false;
                let mut order = None;
                // A window can change without changing the wires, their
                // layers or their order. Recheck visibility, including the
                // margins at the new scale, against that same ordered set.
                let (wires, parts) = if styled {
                    let (styled, slots) = styled_source();
                    if let Some(detail) = window.and_then(|w| motion.take_detail(styled, w)) {
                        prepared = true;
                        (detail.wires, detail.parts)
                    } else {
                        slots.visible(styled, window)
                    }
                } else {
                    let slots = previous
                        .filter(|old| old.source.as_ptr() == Arc::as_ptr(all_wires))
                        .map(|old| old.slots)
                        .unwrap_or_else(|| Arc::new(self.overlay_order(all_wires, included)));
                    let mut omitted = Some(Vec::new());
                    let shown = if let Some(detail) = window.and_then(|w| motion.take_detail(all_wires, w)) {
                        prepared = true;
                        omitted = detail.omitted;
                        (detail.wires, detail.parts)
                    } else {
                        let tile = inst.tile_idx.is_some() && interactive;
                        slots.collect_visible(all_wires, window, &mut omitted, tile)
                    };
                    // A very large plan can also use the order on first
                    // activation. No inactive viewport starts a worker.
                    let motion_order = window.is_some() && interactive && plan_motion::eligible(&slots);
                    if (miss.is_some() || motion_order) && !Scene::low_memory_viewing() && slots.bytes() <= 8 << 20 {
                        order = Some(WindowOrder {
                            source: Arc::downgrade(all_wires),
                            slots,
                            omitted,
                        });
                    }
                    shown
                };
                if window.is_some() && crate::perf::enabled() {
                    crate::perf_record!(
                        "[perf] overlay-window wires={} full={} reason={} styled={} active={} prepared={}",
                        wires.len(), all_wires.len(), miss.map_or("content", |(reason, _)| reason), styled, inst.active, prepared
                    );
                }
                CachedOverlay {
                    active_style: None,
                    motion,
                    window,
                    order,
                    id: window.map_or(overlay_id, |w| w.content_id(overlay_id)),
                    wires: Arc::new(wires),
                    parts: Arc::new(parts),
                }
            };
            let cached = entry
                .and_modify(|held| {
                    if let (Some(window), Some(view)) = (held.window, visible) {
                        let active = interactive && inst.active;
                        let miss = window.miss(view).or_else(|| {
                            (active && held.motion.tighten_after_preview(window, view, held.wires.len()))
                                .then_some("tighten")
                        });
                        // An upload containing the complete ordered source
                        // already covers a pan. Detect it before launching a
                        // worker or picking the longer nonresident timeout.
                        // A deep zoom must still shrink the working set.
                        let miss = miss.filter(|&reason| {
                            reason == "tighten"
                                || !held.order.as_ref().is_some_and(|order| order.complete_for(all_wires))
                        });
                        if active {
                            let now = iced::time::Instant::now();
                            let dragging = self.selection.borrow().input.middle_down;
                            if inst.tile_idx.is_some() && !styled {
                                if let Some(order) = held.order.as_ref().filter(|order| {
                                    order.source.as_ptr() == Arc::as_ptr(all_wires)
                                }) {
                                    held.motion.prepare_close(view, all_wires, &order.slots);
                                }
                            }
                            let resident = miss.is_none().then_some(held.wires.len());
                            preview = held.motion.for_view(view, now, dragging, resident);
                            if preview.is_some() {
                                if !dragging {
                                    self.view_state.plan_preview_at.set(Some(now));
                                    // Use the quiet period to prepare the next exact
                                    // window. Neither the scene nor the GPU is sent
                                    // to the worker, only the immutable ordered set.
                                    if let Some(reason) = miss {
                                        let expanded_from = (reason == "expand").then_some(held.wires.len());
                                        if let Some((wires, slots)) = styled_set.get() {
                                            held.motion.prepare_detail(now, view, wires, slots, false, expanded_from);
                                        } else if let Some(order) = &held.order {
                                            if order.source.as_ptr() == Arc::as_ptr(all_wires) {
                                                held.motion.prepare_detail(
                                                    now, view, all_wires, &order.slots, inst.tile_idx.is_some(), expanded_from,
                                                );
                                            }
                                        }
                                    }
                                }
                                return;
                            }
                        }
                        if !active || miss.is_none() {
                            held.motion.cancel_detail();
                        }
                        if let Some(reason) = miss {
                            // At overview scales the upload often holds almost
                            // the whole plan. Crossing the padded rectangle then
                            // need not repack it. Still shrink on a deep zoom.
                            if reason != "tighten"
                                && held.order.as_ref().is_some_and(|order| order.covers(all_wires, view))
                            {
                                held.motion.cancel_detail();
                                return;
                            }
                            *held = rebuild(
                                Some((reason, held.wires.len())),
                                held.order.take(),
                                std::mem::take(&mut held.motion),
                            );
                        }
                    }
                })
                .or_insert_with(|| rebuild(None, None, Default::default()));
            if let Some(view) = visible.filter(|_| interactive && inst.active && !cached.motion.started()) {
                if styled {
                    let (wires, slots) = styled_source();
                    cached.motion.prepare(view, wires, slots, false);
                } else if let Some(order) = &cached.order {
                    if order.source.as_ptr() == Arc::as_ptr(all_wires) {
                        cached.motion.prepare(view, all_wires, &order.slots, inst.tile_idx.is_some());
                    } else {
                        // A regenerated view set may have the same content
                        // id. Never index a new allocation with old slots.
                        let slots = Arc::new(self.overlay_order(all_wires, included));
                        cached.motion.prepare(view, all_wires, &slots, inst.tile_idx.is_some());
                    }
                }
            }
            // Settle from the same styled wires without re-cloning and
            // re-colouring every block prototype after each gesture.
            cached.active_style = styled_set.into_inner().filter(|(_, order)| {
                retain_style && plan_motion::eligible(order) && order.bytes() <= 8 << 20
            });
            let keep = if interactive && inst.active { cached.motion.id() } else { None };
            (cached.id, Arc::clone(&cached.wires), Arc::clone(&cached.parts), keep)
        };
        Some(ArenaBase {
            wires: Arc::downgrade(&base),
            // Held, not only the split: the resident set can be replaced
            // (a lock change derives a new base) between this view and its
            // prepare, which then fell back to a full arena of the view's set.
            _wires_copy: Some(Arc::clone(&base)),
            content_id,
            patch,
            overlay,
            overlay_id,
            window_source: visible.map(|_| key.0),
            motion_preview: preview,
            keep_motion,
            draw_window: visible,
            overlay_parts,
            overlay_text: Arc::default(),
            hidden: frozen_view.map(|(hidden, _, _)| hidden),
            hidden_sig,
        })
    }
}

#[cfg(test)]
fn plan_for_upload_test() -> ViewportInstance {
    let mut view = ViewportInstance {
        handle: Handle::NULL,
        tile_idx: Some(0),
        screen_rect: Rectangle::with_size(Size::new(1000., 1000.)),
        camera: Camera::default(),
        render_mode: document::entities::ViewportRenderMode::Wireframe2D,
        active: true,
        grid_on: false,
        spacing: crate::scene::ViewSpacing::default(),
        paper_sheet: false,
        sheet_over: false,
    };
    view.camera.target = glam::DVec3::ZERO;
    view.camera.rotation = glam::Quat::IDENTITY;
    view.camera.projection = super::camera::Projection::Orthographic;
    view.camera.distance = 50. / (view.camera.fov_y * 0.5).tan();
    view
}

#[test]
fn raster_uploads_follow_the_view_and_the_source_without_dropping_crossing_images() {
    use crate::scene::model::instance_model::RenderInstance;
    let scene = Scene::new();
    let mut view = plan_for_upload_test();
    let tile = |x: f64| {
        let mut image = ImageModel::from_rgba_rect(
            vec![0; 2048 * 1024 * 4],
            2048,
            1024,
            [x, -200., x + 400., 200.],
        )
        .unwrap();
        image.pixelated = true;
        image
    };
    let here = tile(-200.);
    let there = tile(900.);
    let source = Arc::new(vec![here.clone(), there.clone()]);
    let select = |view: &ViewportInstance, source: &Arc<Vec<ImageModel>>| {
        scene.plan_images_for_view(view, Arc::clone(source))
    };
    let first = select(&view, &source);
    assert_eq!(first.len(), 1);
    assert!(Arc::ptr_eq(&first[0].pixels, &here.pixels));
    view.camera.target.x = 10.;
    assert!(Arc::ptr_eq(&first, &select(&view, &source)));
    view.camera.target.x = 1000.;
    let next = select(&view, &source);
    assert_eq!(next.len(), 1);
    assert!(Arc::ptr_eq(&next[0].pixels, &there.pixels));
    let replaced = Arc::new(vec![here.clone()]);
    assert!(select(&view, &replaced).is_empty());

    let mut pair = vec![here.clone(), here];
    pair[0].render_instance = Some(RenderInstance {
        source_id: 1,
        translation: [0.; 3],
    });
    pair[1].render_instance = Some(RenderInstance {
        source_id: 1,
        translation: [1100., 0., 0.],
    });
    for vertex in &mut pair[1].verts {
        vertex.pos[0] += 1100.;
    }
    assert_eq!(select(&view, &Arc::new(pair)).len(), 2);
    view.camera.projection = super::camera::Projection::Perspective;
    assert!(Arc::ptr_eq(&select(&view, &source), &source));
}

#[test]
fn smooth_layout_rasters_follow_the_view_without_changing_the_sampler() {
    use document::entities::RasterImage;
    use document::types::Vector3;

    let mut scene = Scene::new();
    let raster = RasterImage::with_size("", Vector3::ZERO, 2048., 1024., 1., 1.);
    let handle = scene.add_entity(EntityType::RasterImage(Box::new(raster)));
    let mut view = plan_for_upload_test();
    view.tile_idx = None;
    let mut smooth = ImageModel::from_rgba_rect(
        vec![0; 2048 * 1024 * 4],
        2048,
        1024,
        [900., -50., 1100., 50.],
    )
    .unwrap();
    smooth.pixelated = false;
    let underlay = smooth.clone();
    smooth.entity = Some(handle);
    let source = Arc::new(vec![underlay, smooth]);
    let select = |view: &ViewportInstance| scene.plan_images_for_view(view, Arc::clone(&source));
    let far = select(&view);
    assert_eq!(far.len(), 1);
    assert_eq!(far[0].entity, None);
    view.camera.target.x = 1000.;
    let near = select(&view);
    assert_eq!(near.len(), 2);
    assert_eq!(near[1].entity, Some(handle));
    assert!(!near[1].pixelated);
    view.camera.target.x = 0.;
    view.paper_sheet = true;
    assert!(Arc::ptr_eq(&select(&view), &source));
}

#[test]
fn refedit_plan_keeps_annotation_order_and_reuses_the_base_across_pans() {
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    scene.define_block_raw("Site", Vector3::ZERO, vec![line()]);
    scene.session.document.block_records.get_mut("Site").unwrap().flags.is_xref = true;
    scene.display_settings.display_options.xref = 50;
    let root = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Site", Vector3::ZERO))));
    let background = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Site", Vector3::ZERO))));
    let host = scene.add_entity(line());
    let member = scene.add_entity(line());
    let mut label = document::entities::MText::default();
    label.is_annotative = true;
    scene.define_block_raw("Label", Vector3::ZERO, vec![EntityType::MText(Box::new(label))]);
    let symbol = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Label", Vector3::ZERO))));
    scene.set_refedit_hidden(Some(root));
    scene.begin_refedit_display([member, symbol].into_iter().collect(), Vec::new());
    scene.invalidate_dependency_index();

    let wire = |handle: Handle, x: f32| {
        let mut wire = WireModel::solid(
            handle.value().to_string(), vec![[x, 0., 0.], [x + 1., 0., 0.]], [1.; 4], false,
        );
        wire.aabb = [x, 0., x + 1., 0.];
        wire
    };
    let mut wires = vec![wire(background, 1000.); 8192];
    wires.push(wire(background, 0.));
    wires.push(wire(symbol, 1.));
    wires.push(wire(host, 0.));
    wires.push(wire(member, 1000.));
    let mut wires = Arc::new(wires);
    let mut view = plan_for_upload_test();
    let source = crate::scene::WIRE_CONTENT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let first = scene.view_arena_base(&view, &wires, source, &Default::default(), &Default::default(), false).unwrap();
    let base = first.wires.upgrade().unwrap();
    assert_eq!(base.len(), 2);
    assert_eq!(Scene::handle_from_wire_name(&base[0].name), Some(host));
    assert_eq!(Scene::handle_from_wire_name(&base[1].name), Some(member));
    assert_eq!(first.overlay.len(), 2);
    assert_eq!(Scene::handle_from_wire_name(&first.overlay[0].name), Some(background));
    assert_eq!(Scene::handle_from_wire_name(&first.overlay[1].name), Some(symbol));
    assert!(scene.caches.dependency_index_cache.borrow().is_none());
    view.camera.target.x = 1000.;
    let panned = scene.view_arena_base(&view, &wires, source, &Default::default(), &Default::default(), false).unwrap();
    assert!(Arc::ptr_eq(&base, &panned.wires.upgrade().unwrap()));
    assert_eq!(panned.overlay.len(), 8192);
    assert!(panned.overlay.iter().all(|w| w.aabb[0] == 1000.));

    *Arc::make_mut(&mut wires).last_mut().unwrap() = wire(member, 1003.);
    let edited = crate::scene::WIRE_CONTENT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let next = scene.view_arena_base(&view, &wires, edited, &Default::default(), &Default::default(), false).unwrap();
    assert_ne!(first.content_id, next.content_id);
    assert_eq!(next.wires.upgrade().unwrap()[1].aabb[0], 1003.);
    let (_, _, reached) = scene.model_base_wires(None).unwrap();
    for handle in [background, host, symbol, member] {
        assert_eq!(reached.contains(&handle), handle == background || handle == symbol);
    }
    scene.set_refedit_keep(None);
    assert!(scene.caches.refedit_base.borrow().is_none());
}

#[test]
fn a_window_reuses_unchanged_chunks_without_shifting_their_wire_order() {
    if cfg!(target_arch = "wasm32") || Scene::low_memory_viewing() {
        return;
    }
    let mut view = plan_for_upload_test();
    let mut left = WireModel::default();
    left.aabb = [0., 0., 1., 1.];
    let mut right = left.clone();
    right.aabb = [500., 0., 501., 1.];
    let wires = [left, right];
    let mut members = vec![0; OverlayOrder::WINDOW_CHUNK * 8];
    members[1] = 1;
    let order = OverlayOrder { shared: vec![members], own: vec![0], ..Default::default() };
    let (near, parts) = order.collect_visible(&wires, OverlayWindow::for_view(&view), &mut None, true);
    view.camera.distance *= 1000.;
    let (far, widened) = order.collect_visible(&wires, OverlayWindow::for_view(&view), &mut None, true);
    let (_, sheet) = order.visible(&wires, OverlayWindow::for_view(&view));
    assert_eq!(sheet.len(), 1);
    assert_eq!(near.len() + 1, far.len());
    // The widened window is one element over a power of two.
    assert_eq!(far.capacity(), far.len());
    assert_eq!(parts.len(), 8);
    assert_ne!(parts[0].key, widened[0].key);
    assert_eq!(parts[1].key, widened[1].key);
    assert_eq!(parts[1].range.start + 1, widened[1].range.start);
    assert_eq!(far[1].aabb[0], 500.);
    assert_eq!(widened.last().unwrap().range.end + 1, far.len());
}

#[test]
fn completing_an_overview_keeps_chunk_order_and_only_clears_a_small_remainder() {
    let count = 262_144;
    let wires = [WireModel::default(), WireModel::default(), WireModel::default()];
    let mut group = vec![0; count];
    group.insert(OverlayOrder::WINDOW_CHUNK, 1);
    let order = OverlayOrder { shared: vec![group], own: vec![2], ..Default::default() };
    let mut visible = vec![0; count];
    let mut ranges = vec![0..count];
    let mut omitted = vec![1; 513];
    order.complete_overview(&wires, &mut visible, &mut ranges, &mut omitted);
    assert_eq!(omitted.len(), 513);
    assert_eq!(visible.len(), count);
    omitted = vec![1, 2];
    order.complete_overview(&wires, &mut visible, &mut ranges, &mut omitted);
    assert!(omitted.is_empty());
    assert_eq!(visible.len(), count + 2);
    assert_eq!(visible[ranges[1].start], 1);
    assert_eq!(ranges.last().unwrap().end, count + 1);
    assert_eq!(visible[count + 1], 2);
}

#[test]
fn only_an_exact_complete_order_skips_a_new_visibility_job() {
    let source = Arc::new(vec![WireModel::default()]);
    let mut order = WindowOrder {
        source: Arc::downgrade(&source),
        slots: Arc::new(OverlayOrder { own: vec![0], ..Default::default() }),
        omitted: None,
    };
    assert!(!order.complete_for(&source));
    order.omitted = Some(vec![0]);
    assert!(!order.complete_for(&source));
    order.omitted = Some(Vec::new());
    assert!(order.complete_for(&source));
    assert!(!order.complete_for(&Arc::new(source.as_ref().clone())));
}

#[test]
fn a_window_keeps_an_overview_only_while_every_omitted_wire_is_outside() {
    let mut view = plan_for_upload_test();
    let mut far = WireModel::default();
    far.aabb = [500.0, 0.0, 501.0, 1.0];
    let wires = Arc::new(vec![WireModel::default(), far]);
    let slots = Scene::new().overlay_order(&wires, |_| true);
    let mut omitted = Some(Vec::new());
    let window = OverlayWindow::for_view(&view).unwrap();
    slots.collect_visible(&wires, Some(window), &mut omitted, false);
    assert_eq!(omitted.as_deref(), Some([1].as_slice()));
    let order = WindowOrder { source: Arc::downgrade(&wires), slots: Arc::new(slots), omitted };
    view.camera.target.x = 100.0;
    let next = OverlayWindow::for_view(&view).unwrap();
    assert!(!window.padded().covers(next));
    assert!(order.covers(&wires, next));
    assert!(!order.covers(&Arc::new(wires.as_ref().clone()), next));
    view.camera.target.x = 500.0;
    assert!(!order.covers(&wires, OverlayWindow::for_view(&view).unwrap()));
}

#[test]
fn a_large_plan_only_uploads_nearby_overlay_wires_in_drawing_order() {
    let scene = Scene::new();
    let mut view = plan_for_upload_test();
    let window = OverlayWindow::for_view(&view).unwrap().padded();
    let wires: Vec<_> = (0..128 * 128)
        .map(|index| {
            let x = (index % 128 - 64) as f32 * 10. + 5.;
            let y = (index / 128 - 64) as f32 * 10. + 5.;
            let mut wire = WireModel::default();
            wire.aabb = [x, y, x + 1., y + 1.];
            wire
        })
        .collect();
    let order = scene.overlay_order(&wires, |_| true);
    let (all, _) = order.visible(&wires, None);
    let (near, parts) = order.visible(&wires, Some(window));
    assert_eq!(all.len(), 16_384);
    assert_eq!(near.len(), 400);
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].range, 0..400);
    let in_view = all
        .iter()
        .filter(|w| w.aabb[0].abs() < 100. && w.aabb[1].abs() < 100.);
    assert!(near.iter().map(|w| w.aabb).eq(in_view.map(|w| w.aabb)));

    view.camera.rotation = glam::Quat::from_rotation_x(0.01);
    assert!(OverlayWindow::for_view(&view).is_none());
    view.camera.rotation = glam::Quat::IDENTITY;
    view.camera.projection = super::camera::Projection::Perspective;
    assert!(OverlayWindow::for_view(&view).is_none());
}

#[test]
fn overlay_order_rechecks_visibility_without_regrouping_or_restoring_filtered_wires() {
    let scene = Scene::new();
    let mut view = plan_for_upload_test();
    let wires: Vec<_> = (0..4096)
        .map(|i| {
            let mut wire = WireModel::default();
            let x = if i % 2 == 0 { 0. } else { 500. };
            wire.aabb = [x, 0., x + 1., 1.];
            wire.name = i.to_string().into();
            if i < 4 {
                wire.style_mut().follows_scale = true;
            }
            wire
        })
        .collect();
    let include = |wire: &WireModel| wire.name.as_ref() != "6";
    let order = scene.overlay_order(&wires, include);
    assert_eq!(order.own, [0, 1, 2, 3]);
    assert_eq!(order.shared.len(), 1);
    for (offset, start) in [(0., 0), (500., 1), (0., 0)] {
        view.camera.target.x = offset;
        let window = OverlayWindow::for_view(&view);
        let (shown, parts) = order.visible(&wires, window);
        let expected = (4 + start..wires.len())
            .step_by(2)
            .filter(|&i| i != 6)
            .chain([start, start + 2]);
        assert!(shown.iter().map(|w| &w.name).eq(expected.map(|i| &wires[i].name)));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].range, 0..shown.len() - 2);
    }
}

/// Short pans reuse the same upload. A changed image list (reload, freeze,
/// opacity or draw order) always goes through selection again.
pub(in crate::scene) struct PlanImages {
    source: std::sync::Weak<Vec<ImageModel>>,
    shown: std::sync::Weak<Vec<ImageModel>>,
    region: OverlayWindow,
}

impl Scene {
    fn plan_images_for_view(
        &self,
        inst: &ViewportInstance,
        images: Arc<Vec<ImageModel>>,
    ) -> Arc<Vec<ImageModel>> {
        if inst.paper_sheet || images.is_empty() {
            return images;
        }
        let Some(view) = OverlayWindow::for_view(inst) else {
            return images;
        };
        let key = self.instance_id_for(inst);
        let mut cache = self.caches.plan_images.borrow_mut();
        let source = Arc::downgrade(&images);
        if let Some(old) = cache.get(&key) {
            if old.source.ptr_eq(&source) && old.region.covers(view) {
                if let Some(shown) = old.shown.upgrade() {
                    return shown;
                }
            }
        }
        // A sheet smooths even ordinary raster images. The magnification
        // filter alone cannot identify them in a floating viewport. Keep
        // underlays and unknown smooth images on the ordinary path.
        let region = view.padded();
        let outside = |image: &ImageModel| {
            image.pixels.len() >= 8 * 1024 * 1024
                && !region.contains_image(image)
                && (image.pixelated
                    || matches!(
                        image
                            .entity
                            .and_then(|h| self.session.document.get_entity(h)),
                        Some(EntityType::RasterImage(_))
                    ))
        };
        let shown = if images.iter().any(outside) {
            // If one placement is visible keep the whole instance group:
            // all copies share a texture and the first sets its origin.
            let keep: rustc_hash::FxHashSet<_> = images
                .iter()
                .filter(|image| !outside(image))
                .filter_map(|image| image.render_instance.map(|i| i.source_id))
                .collect();
            Arc::new(
                images
                    .iter()
                    .filter(|image| {
                        !outside(image)
                            || image
                                .render_instance
                                .is_some_and(|i| keep.contains(&i.source_id))
                    })
                    .cloned()
                    .collect(),
            )
        } else {
            Arc::clone(&images)
        };
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] raster-window shown={} full={}",
                shown.len(),
                images.len()
            );
        }
        if cache.len() > self.frame_wire_set_count() + 4 {
            cache.clear();
        }
        cache.insert(
            key,
            PlanImages {
                source,
                shown: Arc::downgrade(&shown),
                region,
            },
        );
        shown
    }
}

pub(in crate::scene) struct CachedOverlay {
    active_style: Option<(Arc<Vec<WireModel>>, Arc<OverlayOrder>)>,
    order: Option<WindowOrder>,
    motion: plan_motion::Motion,
    window: Option<OverlayWindow>,
    id: u64,
    wires: Arc<Vec<WireModel>>,
    parts: Arc<Vec<OverlayPart>>,
}

pub(in crate::scene) struct RefeditBase {
    source: u64,
    generation: u64,
    wires: Arc<Vec<WireModel>>,
    reached: Arc<rustc_hash::FxHashSet<Handle>>,
}

impl Scene {
    /// Partition once per wire generation, preserving the normal draw order
    /// of annotative objects, locked layers and faded references. Scale walks
    /// follow the same base_without_walks path as other overlays.
    fn refedit_model_base(
        &self,
        all_wires: &[WireModel],
        source: u64,
    ) -> (Arc<Vec<WireModel>>, u64, Arc<rustc_hash::FxHashSet<Handle>>) {
        let mut cached = self.caches.refedit_base.borrow_mut();
        if cached.as_ref().is_none_or(|entry| entry.source != source) {
            let roots = all_wires.iter().filter_map(|w| Self::handle_from_wire_name(&w.name)).collect();
            let reached = self.refedit_overlay_roots(roots);
            let wires = all_wires
                .iter()
                .filter(|w| Self::handle_from_wire_name(&w.name).is_none_or(|h| !reached.contains(&h)))
                .cloned()
                .collect();
            *cached = Some(RefeditBase {
                source,
                generation: crate::scene::WIRE_CONTENT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                wires: Arc::new(wires),
                reached: Arc::new(reached),
            });
        }
        let entry = cached.as_ref().unwrap();
        (Arc::clone(&entry.wires), entry.generation, Arc::clone(&entry.reached))
    }
}

/// A run of an overlay's wires that other views may draw alike, and the key of
/// what it draws.
#[derive(Clone, Debug)]
pub(in crate::scene) struct OverlayPart {
    pub(in crate::scene) key: u64,
    pub(in crate::scene) range: std::ops::Range<usize>,
}

/// The least a layer's overlay wires weigh to be uploaded as a part of their
/// own: below it, one more buffer for each view saves less than it costs.
const SHARED_OVERLAY_PART_BYTES: usize = 256 << 10;

struct WindowOrder {
    source: std::sync::Weak<Vec<WireModel>>,
    slots: Arc<OverlayOrder>,
    /// Complete list of excluded slots, only when short.
    omitted: Option<Vec<usize>>,
}

impl WindowOrder {
    fn complete_for(&self, wires: &Arc<Vec<WireModel>>) -> bool {
        self.source.as_ptr() == Arc::as_ptr(wires)
            && self.omitted.as_ref().is_some_and(Vec::is_empty)
    }

    fn covers(&self, wires: &Arc<Vec<WireModel>>, view: OverlayWindow) -> bool {
        if self.source.as_ptr() != Arc::as_ptr(wires) {
            return false;
        }
        let mut margins = rustc_hash::FxHashMap::default();
        self.omitted.as_ref().is_some_and(|omitted| {
            omitted.iter().all(|&i| !view.intersects(&wires[i], &mut margins))
        })
    }
}

#[derive(Default)]
struct OverlayOrder {
    // Only the close-up worker populates this, once per immutable order.
    index: std::sync::OnceLock<Option<OverlayIndex>>,
    shared: Vec<Vec<usize>>,
    own: Vec<usize>,
}

impl Scene {
    /// Group before filtering: a pan must never reorder overlapping objects
    /// by taking a layer below the sharing threshold.
    /// A sheet's viewports at one scale draw the same objects the scale
    /// reaches. Each froze other layers, though, so their overlays differ as a
    /// whole and each was uploaded on its own: a fence linetype walked along
    /// a site took 37 MB of video memory in each of 36 viewports. Cut by the
    /// layer of the object that draws them, the overlays share their heavy
    /// parts, which are uploaded once (`MultiPipeline::shared_overlays`). An
    /// object's wires stay together and in their order, but for the walks
    /// inside a reference: those are parts of their own.
    fn overlay_order(
        &self,
        wires: &[WireModel],
        include: impl Fn(&WireModel) -> bool,
    ) -> OverlayOrder {
        let document = &self.session.document;
        let mut layer_of_handle: rustc_hash::FxHashMap<u64, usize> = Default::default();
        let mut layers: rustc_hash::FxHashMap<&str, usize> = Default::default();
        // Two for each layer: what holds still, then the walks inside
        // references, which a zoom changes and must not take the rest along.
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        for (index, wire) in wires.iter().enumerate().filter(|(_, w)| include(w)) {
            let handle = Scene::handle_from_wire_name(&wire.name).map_or(0, |handle| handle.value());
            let layer = *layer_of_handle.entry(handle).or_insert_with(|| {
                let layer = document
                    .get_entity(Handle::new(handle))
                    .map_or("", |entity| entity.common().layer.as_str());
                let next = layers.len();
                let layer = *layers.entry(layer).or_insert(next);
                groups.resize_with(groups.len().max(2 * layer + 2), Default::default);
                layer
            });
            let group = 2 * layer + usize::from(wire.follows_scale());
            groups[group].0 += wire.estimated_resident_bytes();
            groups[group].1.push(index);
        }
        let mut order = OverlayOrder::default();
        for (bytes, members) in groups {
            if bytes >= SHARED_OVERLAY_PART_BYTES {
                order.shared.push(members);
            } else if order.own.is_empty() {
                order.own = members;
            } else {
                order.own.extend(members);
            }
        }
        // Unshared wires follow the shared parts in original input order.
        if !order.own.is_sorted() {
            order.own.sort_unstable();
        }
        order
    }
}

impl OverlayOrder {
    const WINDOW_CHUNK: usize = 8192;

    fn bytes(&self) -> usize {
        self.shared.capacity() * std::mem::size_of::<Vec<usize>>()
            + (self.own.capacity() + self.shared.iter().map(Vec::capacity).sum::<usize>())
                * std::mem::size_of::<usize>()
    }

    /// Repacking an almost complete model for the few remaining wires
    /// can block the next wheel event. Keep a bounded remainder in the
    /// original group order, including the same chunk boundaries. Charge
    /// each block placement for its children, even for shared definitions.
    fn complete_overview(
        &self,
        wires: &[WireModel],
        slots: &mut Vec<usize>,
        ranges: &mut Vec<std::ops::Range<usize>>,
        omitted: &mut Vec<usize>,
    ) {
        fn fits(wire: &WireModel, budget: &mut usize, depth: usize) -> bool {
            let Some(left) = budget.checked_sub(wire.estimated_resident_bytes()) else {
                return false;
            };
            *budget = left;
            wire.stub().is_none_or(|stub| {
                depth > 0 && stub.prototype.iter().all(|w| fits(w, budget, depth - 1))
            })
        }
        let mut budget = 4 << 20;
        if slots.len() < 262_144
            || omitted.is_empty()
            || omitted.len() > 512
            || !omitted.iter().all(|&i| fits(&wires[i], &mut budget, 8))
        {
            return;
        }
        slots.clear();
        ranges.clear();
        for members in self.shared.iter().flat_map(|group| group.chunks(Self::WINDOW_CHUNK)) {
            let start = slots.len();
            slots.extend_from_slice(members);
            ranges.push(start..slots.len());
        }
        slots.extend_from_slice(&self.own);
        omitted.clear();
    }

    fn visible(&self, wires: &[WireModel], window: Option<OverlayWindow>) -> (Vec<WireModel>, Vec<OverlayPart>) {
        self.collect_visible(wires, window, &mut None, false)
    }

    fn collect_visible(
        &self,
        wires: &[WireModel],
        window: Option<OverlayWindow>,
        omitted: &mut Option<Vec<usize>>,
        tile: bool,
    ) -> (Vec<WireModel>, Vec<OverlayPart>) {
        let mut test = OverlayIndex::test(self.index.get().and_then(Option::as_ref), wires, window);
        let mut visible = |&slot: &usize| {
            if test(slot) {
                return Some(slot);
            }
            if let Some(slots) = omitted {
                if slots.len() < 4096 {
                    slots.push(slot);
                } else {
                    *omitted = None;
                }
            }
            None
        };
        // Growing a large vector of WireModels can retain close to twice
        // the size of the visible set. Count in compact source slots first
        // for bounded, interactive-size orders, then clone each wire once.
        let compact = window.is_some() && plan_motion::eligible(self)
            && self.bytes() <= 8 << 20 && !Scene::low_memory_viewing();
        let mut slots = Vec::new();
        let mut ordered = Vec::new();
        let mut append = |members: &[usize]| {
            let hits = members.iter().filter_map(&mut visible);
            if compact {
                slots.extend(hits);
                slots.len()
            } else {
                ordered.extend(hits.map(|i| wires[i].clone()));
                ordered.len()
            }
        };
        // Divide in source order, before culling. Entering or leaving a
        // narrow strip must not invalidate an entire large layer's upload.
        // Unchanged slices are found by their usual content hash, so they
        // still share GPU buffers between views and across adjacent pans.
        // Keep the original grouping for sheets: many viewports can
        // redraw together, where multiplying the batches costs more.
        let chunk = if tile && window.is_some() && plan_motion::eligible(self) {
            Self::WINDOW_CHUNK
        } else {
            usize::MAX
        };
        let mut ranges = Vec::new();
        let mut start = 0;
        for members in self.shared.iter().flat_map(|group| group.chunks(chunk)) {
            let end = append(members);
            if end > start {
                ranges.push(start..end);
                start = end;
            }
        }
        append(&self.own);
        if compact {
            if let Some(missing) = omitted.as_mut().filter(|_| tile) {
                self.complete_overview(wires, &mut slots, &mut ranges, missing);
            }
            ordered = slots.into_iter().map(|i| wires[i].clone()).collect();
        }
        let parts = ranges.into_iter().map(|range| {
            let mut hasher = rustc_hash::FxHasher::default();
            hash_overlay_part(&ordered[range.clone()], &mut hasher);
            OverlayPart { key: std::hash::Hasher::finish(&hasher) | 1, range }
        }).collect();
        (ordered, parts)
    }
}

impl Scene {
    /// `base` without the wires walked along complex linetypes
    /// ([`WireModel::follows_scale`]), kept for its content `gen`, and whether
    /// anything was cut. A base that walks nothing is returned as it is.
    fn base_without_walks(
        &self,
        base: Arc<Vec<WireModel>>,
        gen: u64,
        face_split: bool,
    ) -> (Arc<Vec<WireModel>>, bool) {
        let mut cache = self.caches.base_walk_cut.borrow_mut();
        let cut = match cache.as_ref() {
            Some((of, split, cut)) if *of == gen && *split == face_split => cut.clone(),
            _ => {
                let cut = base.iter().any(WireModel::follows_scale).then(|| {
                    Arc::new(base.iter().filter(|wire| !wire.follows_scale()).cloned().collect::<Vec<_>>())
                });
                *cache = Some((gen, face_split, cut.clone()));
                cut
            }
        };
        match cut {
            Some(cut) => (cut, true),
            None => (base, false),
        }
    }
}

/// A highlight colour for the halo mask: full alpha, the opacity setting is
/// applied by the composite.
fn opaque([r, g, b, _]: [f32; 4]) -> [f32; 4] {
    [r, g, b, 1.0]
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
