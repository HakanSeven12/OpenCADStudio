pub use crate::entities::names::valid_block_name;
pub use crate::entities::common::sanitized_table_name;
pub use crate::perf::OpenTimings;
// Scene modules grouped by role:
//   convert — DXF/ACIS entities → solids & tessellated geometry
//   text    — LFF stroke + TrueType font engines and shaping
//   model   — per-entity GPU render models (wire, hatch, mesh, image, object)
//   pick    — hit-testing, selection, grips, spatial index, xclip
//   view    — camera, transforms, viewport, render pipeline driver
//   cache   — block-definition and property caches
pub mod analysis;
pub mod view_spec;
pub use point_table::WireSet;
pub use view_spec::{PickView, ViewSpec};
pub use ocs_session::annotative;
pub use ocs_session::{is_face_part, PickedBoundary, SubModes, SUB_PART_EDGE, SUB_PART_VERTEX};
mod arch_bodies;
mod off_plan;
pub mod assoc_array;
pub mod assoc_array_grips;
pub mod auto_constrain;
mod backdrop;
pub mod block_action_bars;
pub mod block_actions;
pub mod block_alignment;
pub mod block_authoring;
pub mod block_basepoint;
pub mod block_construction;
pub mod block_distance_parameter;
pub mod block_grips;
pub mod block_lookup;
pub use ocs_session::block_metadata;
pub mod block_orientation_parameter;
pub mod block_parameter_properties;
pub mod block_parameters_manager;
pub mod block_point_parameter;
pub mod block_properties_table;
pub mod block_service;
pub mod block_visibility;
pub use crate::entities::bounds;
pub mod bricscad_parameters;
pub mod cache;
pub mod compare;
pub mod convert;
pub mod creation_style;
pub mod frame;
mod image_bind;
pub mod cloud_look;
pub mod cloud_snap;
mod views_aside;
pub mod hidden_clouds;
pub use crate::entities::hyperlink;
pub mod linetype_service;
pub mod live_map;
pub mod model;
pub mod parts;
pub mod pick;
pub mod pipeline;
pub mod plot_edges;
mod plot_hiding;
pub use plot_hiding::section;
mod raised;
pub mod raster_reseed;
#[cfg(not(target_arch = "wasm32"))]
mod viewport_rasters;
pub mod raster_scale;
pub mod reaper;
pub mod render_graph;
pub mod block_search;
pub mod clip_boundary;
pub mod section_cull;
pub mod sub_select;
pub mod civil_follow;
pub mod follow_line;
pub mod composite_surface;
pub mod surface_explorer;
pub mod surface_intersect;
pub mod grading;
pub mod surface_tie;
pub mod text;
pub mod true_curves;
pub mod view;
mod view_history;
pub mod view_marks;

// Topic submodules split out of this root (each contributes `impl Scene`
// blocks and/or free functions). Pure text-move from the original mod.rs.
#[cfg(test)]
mod annotation_visibility_tests;
#[cfg(test)]
mod deferred_meshes_tests;
#[cfg(test)]
mod annotative_memo_tests;
#[cfg(test)]
mod dimension_text_grip_tests;
#[cfg(test)]
mod ucsicon_roundtrip_tests;
#[cfg(test)]
mod attribute_over_wipeout_tests;
#[cfg(test)]
mod sheet_frozen_layer_tests;
#[cfg(test)]
mod block_solid_fill_tests;
mod boundary;
mod boundary_gaps;
mod camera_ops;
#[cfg(test)]
mod draw_guard_key_tests;
#[cfg(test)]
mod face3d_highlight_index_tests;
#[cfg(test)]
mod hidden_line_face_color_tests;
#[cfg(test)]
mod dwg_edit_after_open_tests;
#[cfg(test)]
mod inline_bylayer_text_tests;
#[cfg(test)]
mod screen_palette_tests;
mod layer_restore;
#[cfg(test)]
mod layer_visibility_block_cache_tests;
#[cfg(test)]
mod layer_visibility_block_editor_tests;
#[cfg(test)]
mod layer_walk_display_tests;
#[cfg(test)]
mod layout_plot_settings_cache_tests;
#[cfg(test)]
mod ole_frame_plot_tests;
#[cfg(test)]
mod ole_resolution_tests;
mod open_space;
#[cfg(test)]
mod reference_only_tests;
#[cfg(test)]
mod point_table_tests;
#[cfg(test)]
mod resident_patch_adds_tests;
#[cfg(test)]
mod resident_patch_shorter_runs_tests;
#[cfg(test)]
mod solid_box_select_tests;
#[cfg(test)]
mod hidden_plot_outline_tests;
#[cfg(test)]
mod hidden_plot_tests;
#[cfg(test)]
mod solid_highlight_outline_tests;
#[cfg(test)]
mod sub_part_tests;
#[cfg(test)]
mod solid_outline_detail_tests;
pub use camera_ops::{add_background, copy_background, erase_background};
pub use raster_reseed::{ReseedDone, ReseedJob};
pub mod center_native;
pub mod centerline;
mod center_marks;
pub use crate::entities::centermark;
pub mod clipboard;
pub mod dimension_assoc;
pub mod dimension_assoc_chain;
pub use crate::entities::drawing_vars;
pub mod explode;
pub mod mline_style;
pub use dimension_assoc::{ReferenceStatus, ResolvedReference};
pub use page_setup::{apply_default_page_setup, document_page_setups, rotated_margins};
mod dwg_native_constraints;
mod entity;
pub use camera_ops::named_view_center;
pub use camera_ops::FindZoom;
pub use crate::display::hatch_model::gradient_tint_color;
pub use entity::filled_hatch_paths;
pub use entity::normalize_block_terminators;
pub use entity::wire_thumbnail_bgra;
pub use entity::CreateBlockOptions;
mod group_layer;
mod named_selections;
mod reveal;
pub mod slot_table;
pub mod point_table;
pub use named_selections::{NamedSelectionRecall, NamedSelectionVisibility};
/// The one grip a whole picked group shows (GROUPDISPLAYMODE 1 and 2), at
/// the centre of its extents: each member carries it, so dragging it moves
/// the whole group.
pub const GROUP_GRIP_ID: usize = usize::MAX - 3;
#[cfg(test)]
mod hatch_boundary;
pub mod layout;
#[cfg(test)]
mod layout_viewport_tests;
mod limits;
pub mod modify;
#[cfg(test)]
mod selection_preview_tests;
#[cfg(test)]
mod sheet_underlay_tests;
#[cfg(test)]
mod sheet_paper_change_tests;
pub mod table_content;
pub use ocs_session::table_fields;
pub use modify::inverse_affine;
pub use modify::remap_copied_reactors;
pub use modify::remap_copied_viewport_clips;
mod mspace;
pub use mspace::ViewportScreenRegion;
pub mod named_parameters;
mod outline_detail;
mod page_setup;
mod paper;
pub mod plan_sheets;
pub mod preview;
mod project;
pub mod reference_only;
pub mod scene_markers;
mod selection;
mod viewport_areas;
mod viewport_color;
pub use selection::TableCellSelection;
pub use selection::SELECT_SIMILAR_DEFAULT;
pub use viewport_areas::ViewportArea;
#[cfg(test)]
mod base_walk_tests;
#[cfg(test)]
mod hidden_cloud_tests;
#[cfg(test)]
mod shared_overlay_tests;
#[cfg(test)]
mod plot_style_base_tests;
#[cfg(test)]
mod frozen_view_text_tests;
#[cfg(test)]
mod frozen_fill_tests;
#[cfg(test)]
mod viewport_fill_shape_tests;
#[cfg(test)]
mod clip_gradient_tests;
#[cfg(test)]
mod model_view_plot_tests;
#[cfg(test)]
mod viewport_fill_colour_tests;
#[cfg(test)]
mod viewport_solid_plot_tests;
#[cfg(test)]
mod locked_fill_fade_tests;
#[cfg(test)]
mod locked_text_fade_tests;
#[cfg(test)]
mod plot_style_fade_tests;
#[cfg(test)]
mod locked_nested_fade_tests;
#[cfg(test)]
mod frozen_view_placements_tests;
#[cfg(test)]
mod last_used_sheet_tests;
#[cfg(test)]
mod layout_switch_reuse_tests;
#[cfg(test)]
mod block_walk_tests;
#[cfg(test)]
mod layout_frame_wires_tests;
#[cfg(test)]
mod layout_saved_without_sheet_tests;
#[cfg(test)]
mod paper_sheet_depth_tests;
#[cfg(test)]
mod view_nobody_looked_through_tests;
#[cfg(test)]
mod hatch_elevation_depth_tests;
#[cfg(test)]
mod viewport_areas_tests;
#[cfg(test)]
mod viewport_depth_tests;
pub mod viewport_dimension_pick;
#[cfg(test)]
mod viewport_freeze_block_member_tests;
#[cfg(test)]
mod off_layer_reference_tests;
pub mod viewport_ref;
pub mod viewport_walk;
mod wide_lines;
#[cfg(test)]
mod viewport_underlay_tests;
pub use selection::pe_url_of;
pub mod parametric_constraints;
pub use crate::entities::xref_info;
pub mod parametric_solve;

#[cfg(any(test, feature = "test-hooks"))]
pub use boundary::PLACES_EXAMINED;
pub use boundary::{
    boundary_entities, boundary_entities_from_sources, boundary_faces, boundary_faces_around,
    boundary_polyline_entities, entity_boundary_source_on_plane, exact_hatch_paths,
    hatch_boundary_rings, hatch_path_ring, live_segments_for_curves, remap_hatch_associations,
    ring_source_handles, rings_source_handles, selected_faces, separated_hatch_path_groups,
    sources_near_rings, unique_rings, BoundarySource,
};
pub use boundary::{drawn_hatch_path, new_hatch_paths, HatchLoopSource};
pub use boundary_gaps::{boundary_gaps_among, boundary_gaps_around};

// Parallel tessellation free functions live in `convert::tess` (alongside the
// other tessellation code); re-exported here so this root and sibling topic
// modules (each does `use super::*`) keep referencing them unqualified.
pub use convert::tess::{
    entity_world_aabb_f64, is_unindexable_entity, tessellate_entity_dim_text,
};

/// The box the spatial index holds an object by: its own, grown over what
/// plugins show with it, or theirs alone when it stands in for the object.
fn indexed_aabb(
    document: &Document,
    attached: &ocs_session::attached_graphics::AttachedStore,
    scale: f64,
    entity: &EntityType,
) -> Option<[f64; 4]> {
    let own = entity_world_aabb_f64(entity)?;
    let handle = entity.common().handle;
    if !attached.has(handle) {
        return Some(own);
    }
    // Lines that are not drawn are not found either.
    let own = if attached.replaced_by(handle).is_some() {
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]
    } else {
        own
    };
    attached.entities(entity.common(), scale).iter().try_fold(own, |all, part| {
        let (min, max) = crate::entities::bounds::entity_bounds_in(document, part);
        let grown =
            [all[0].min(min[0]), all[1].min(min[1]), all[2].max(max[0]), all[3].max(max[1])];
        grown.iter().all(|v| v.is_finite()).then_some(grown)
    })
}

/// The xdata application a paper layout's "show every annotative object" lives
/// under.
const LAYOUT_ANNOTATION_VISIBILITY_APP: &str = "AcadAnnoAV";

/// Result of `Scene::entity_index()`. The wire path queries `tree` for
/// view-rect candidates and also always emits `unbounded_handles`
/// (entities with no usable bbox — legacy `UNBOUNDED_AABB` sentinel).
#[derive(Clone)]
pub struct EntityIndex {
    pub tree: pick::quadtree::QuadTree,
    pub unbounded_handles: Vec<Handle>,
    // Association points can extend beyond the drawn entity (e.g. a
    // trimmed ellipse's axes). Never enlarge the boxes used for culling.
    dimension_extras: Vec<Handle>,
}

impl Scene {
    /// The viewport whose layer overrides style a model-space build. `None`
    /// when no layer overrides anything in it: such a viewport draws the
    /// model like any other, so it shares the tessellation memo with the
    /// model view and the other viewports at its scale instead of clearing
    /// it (#3723: every viewport of every layout re-tessellated the model).
    pub(crate) fn model_style_viewport(&self, style_viewport: Option<Handle>) -> Option<Handle> {
        use document::objects::KnownXRecordKind as Kind;
        let doc = &self.session.document;
        style_viewport.or(self.session.active_viewport).filter(|viewport| {
            doc.layers.iter().any(|layer| {
                [
                    Kind::LayerViewportColorOverride,
                    Kind::LayerViewportLinetypeOverride,
                    Kind::LayerViewportLineweightOverride,
                    Kind::LayerViewportAlphaOverride,
                ]
                .into_iter()
                .any(|kind| doc.layer_viewport_overrides(layer.handle, kind).iter().any(|(handle, _)| handle == viewport))
            })
        })
    }

    /// Layers `viewport` overrides any property of.
    pub(crate) fn viewport_restyled_layers(&self, viewport: Handle) -> Vec<Handle> {
        use document::objects::KnownXRecordKind as Kind;
        let doc = &self.session.document;
        doc.layers
            .iter()
            .filter(|layer| {
                [
                    Kind::LayerViewportColorOverride,
                    Kind::LayerViewportLinetypeOverride,
                    Kind::LayerViewportLineweightOverride,
                    Kind::LayerViewportAlphaOverride,
                ]
                .into_iter()
                .any(|kind| doc.layer_viewport_overrides(layer.handle, kind).iter().any(|(handle, _)| *handle == viewport))
            })
            .map(|layer| layer.handle)
            .collect()
    }
}

/// A Civil 3D object: drawn from its record, its markers and labels are
/// sized by the current annotation scale, so a new scale redraws it.
fn civil_follows_annotation_scale(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Extended(x)
        if matches!(&x.data, document::entities::ExtendedEntityData::Civil(data) if data.civil_kind().is_some()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnnotationWires {
    None,
    WalksOnly,
    Whole,
}

/// Whether `layer` is off, frozen or left out by the LAYWALK set `walk`.
fn layer_hidden_in(document: &Document, walk: Option<&HashSet<Handle>>, layer: &str) -> bool {
    document.layers.get(layer).is_some_and(|record| {
        record.flags.off
            || record.flags.frozen
            || walk.is_some_and(|walk| !walk.contains(&record.handle))
    })
}

/// The style a viewport plots in: its shade plot (1 wireframe, 2 hidden,
/// 3 rendered), or the style it displays.
fn viewport_plot_mode(
    viewport: &document::entities::Viewport,
) -> document::entities::ViewportRenderMode {
    match viewport.shade_plot_mode {
        1 => document::entities::ViewportRenderMode::Wireframe2D,
        2 => document::entities::ViewportRenderMode::HiddenLine,
        3 => document::entities::ViewportRenderMode::GouraudShaded,
        _ => viewport.render_mode,
    }
}

pub use entity::BlockObjectMode;
pub use model::hatch_model::HatchModel;
pub use preview::{AreaPreviewRegion, AreaPreviewSource};
pub use model::image_model::ImageModel;
pub use model::mesh_model::{MeshList, MeshLodSet};
pub use model::object::{GripApply, GripDef};
pub use model::wire_model::{WireGeom, WireModel};
use pick::interaction_index::{InteractionCandidates, InteractionIndex, SnapQueryCategory};
use pick::point_query::PointArea;
pub use parametric_solve::status::{display_color, normalize_color};
pub use pick::selection_state::SelectionState;
pub use project::{PlotImage, UnderlayPage};
pub use scale_list::ViewportLayers;
pub use page_setup::NO_DEVICE_STORED_NAME;
pub use pipeline::uniforms::Uniforms;
pub use pipeline::viewcube::{
    hit_test, hit_test_cardinal, hover_id, CubeRegion, NudgeDir, VIEWCUBE_DRAW_PX, VIEWCUBE_PAD,
    VIEWCUBE_PX, VIEWCUBE_REGION_PX, VIEWCUBE_RENDER_PX,
};
pub use view::camera::Camera;
pub use view::camera::Projection;
pub use view_spacing::ViewSpacing;

use crate::entities::transform::EntityTransform;
use document::entities::{Block, BlockEnd, Insert as DxfInsert};
use document::entities::{
    BoundaryEdge, BoundaryPath, Hatch as DxfHatch, PolylineEdge, Solid as DxfSolid,
};
use document::objects::ObjectType;
use document::tables::normalize_name;
use document::types::Vector2;
use document::{Document, EntityType, Handle, TableEntry};
use glam;
use iced::time::Duration;
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
pub use crate::entities::insert::BlockScalePolicy;
pub use crate::entities::insert::INSERT_ATTRIBUTE_RANK;
pub use crate::entities::viewport::vp_effective_scale;

/// Global counter so every Scene and every geometry mutation gets a
/// process-wide unique epoch. This prevents two different tabs (Scenes)
/// from ever sharing the same epoch value, which would cause the shared
/// GPU Pipeline to skip re-uploading geometry when switching tabs.
static GEOMETRY_EPOCH: AtomicU64 = AtomicU64::new(1);

/// Process-wide monotonic id stamped each time the Model wire set is built.
/// The set is held static across camera moves, so the id stays the same every
/// frame until the geometry epoch changes — it uniquely identifies a wire
/// buffer's *content* across frames. The GPU pipeline gates wire re-upload on
/// it: an unchanged id means the world-space wire buffer is not re-sent.
/// Monotonic (never reused) → free of the ABA hazard a raw `Arc` pointer would
/// carry when an address is freed and reallocated.
static WIRE_CONTENT_GEN: AtomicU64 = AtomicU64::new(1);

/// How a single entity changed in a geometry bump. `Modified` covers both a
/// coordinate edit and a property (colour / layer / linetype) change — anything
/// that alters the entity's tessellated output. A property-only recolour that
/// could touch just the GPU WireConst slot is folded into `Modified` for now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
    /// Only extended data that nothing in the program reads. Never enters the
    /// geometry journal; see [`Scene::note_record_changes`].
    Record,
}

/// One geometry mutation's delta record. `changes` names the exact handles that
/// changed; `full` marks a mutation that can't enumerate its handles (undo/redo,
/// file open, style/display change, any bulk op) and forces every consumer that
/// spans it to fall back to a whole-drawing rebuild. Every `geometry_epoch` bump
/// pushes exactly one of these so the journal is never missing a step.
struct GeometryDelta {
    epoch: u64,
    changes: Vec<(Handle, ChangeKind)>,
    /// Cache-category membership captured immediately before a Removed entity
    /// leaves the document. Presence with value 0 means "known unrelated";
    /// absence means the caller removed it outside the tracked primitives and
    /// consumers must remain conservative.
    removed_categories: HashMap<Handle, u16>,
    full: bool,
    visibility_only: bool,
    /// Only the view inside a floating viewport moved. Its paper frame is unchanged.
    viewport_camera_only: bool,
    /// For a hide-only change, only these block users can need replacement
    /// pick geometry. Direct entities are filtered by visibility on query.
    hide_pick_replacements: Option<Vec<Handle>>,
}

/// The desk a paper layout lays its sheet on — the surface visible around the
/// page. Distinct from both the page (`paper_bg_color`) and the model canvas
/// (`bg_color`); if the desk took either of those colours the page edge would
/// vanish into its own surround.
pub const PAPER_DESK_COLOR: [f32; 4] = [138.0 / 255.0, 138.0 / 255.0, 138.0 / 255.0, 1.0];

const CACHE_CATEGORY_ANNOTATIVE: u16 = 1 << 0;
const CACHE_CATEGORY_HATCH: u16 = 1 << 1;
const CACHE_CATEGORY_WIPEOUT: u16 = 1 << 2;
const CACHE_CATEGORY_IMAGE: u16 = 1 << 3;
const CACHE_CATEGORY_MESH: u16 = 1 << 4;
const CACHE_CATEGORY_INTERACTION: u16 = 1 << 5;
const CACHE_CATEGORY_TEXT: u16 = 1 << 6;
const CACHE_CATEGORY_INSERT_HATCH: u16 = 1 << 7;

/// Cached Face3D partition and the positions occupied by faces in its source.
type FaceWireSplit = (Arc<Vec<WireModel>>, Option<Arc<Vec<WireModel>>>, Arc<Vec<usize>>);

#[cfg(test)]
mod wire_gpu_patch_tests;

/// Labels map into (0, 2): draw order only ever moves 2D geometry towards
/// the camera. A negative bias pushed lines lying on a solid's face behind
/// that face in shaded views (#3119); 0 stays the true depth of 3D geometry.
/// The scale stays 2^-30 so neighbours (and a block's text over its own
/// wipeout) keep their depth separation (#3138).
/// Keep `entry` as its space's (`.1`) cached value, newest last, among the few
/// spaces a session moves between (model, the viewports of a sheet).
fn keep_by_space<T>(cache: &mut Vec<(u64, u64, T)>, entry: (u64, u64, T)) {
    cache.retain(|(_, space, _)| *space != entry.1);
    cache.push(entry);
    let excess = cache.len().saturating_sub(CACHED_SPACES);
    cache.drain(..excess);
}

/// Values built ahead for other spaces, taken only into free places and as
/// the oldest, never over what the cache holds for a space.
fn offer_by_space<T>(cache: &mut Vec<(u64, u64, T)>, epoch: u64, offered: Vec<(u64, T)>) {
    for (space, value) in offered {
        if cache.len() < CACHED_SPACES && !cache.iter().any(|(_, held, _)| *held == space) {
            cache.insert(0, (epoch, space, value));
        }
    }
}

const CACHED_SPACES: usize = 4;

struct PaperViewportCache {
    epoch: u64,
    layout: String,
    layout_block: Handle,
    sheet: Handle,
    content: Arc<Vec<Handle>>,
    paper_limits: Option<((f64, f64), (f64, f64))>,
}

struct PaperSheetRenderCache {
    epoch: u64,
    /// Signature of the layer walk the sheet is shown through.
    layer_walk: u64,
    layout: String,
    selected: u64,
    paper_bg: [f32; 4],
    /// The sheet's annotation scale and whether its layout shows every scale:
    /// together they decide which annotative fills the sheet shows.
    annotation_scale: Option<Handle>,
    annotation_all_visible: bool,
    /// The layers the sheet viewport freezes (`Scene::sheet_frozen_layers`),
    /// as their signature.
    sheet_frozen: u64,
    hatches: Arc<Vec<HatchModel>>,
    /// The block references that placed fills in `hatches`: one repointed to
    /// a block without fills (BLOCKREPLACE) still changes them.
    fill_hosts: rustc_hash::FxHashSet<Handle>,
    wipeouts: Arc<Vec<HatchModel>>,
    images: Arc<Vec<ImageModel>>,
}

/// Bound on the geometry-delta ring. A consumer that fell more than this many
/// mutations behind (or predates the oldest retained delta) can't be replayed
/// and does a one-time full rebuild — the safe fallback, not a correctness hole.
const GEOMETRY_JOURNAL_CAP: usize = 256;
/// How long the record journal grows before it drops what is outdated.
const RECORD_JOURNAL_ROOM: usize = 1024;

/// Whether the persistent per-entity GPU wire arena (`OCS_WIRE_GPU_PATCH`) is
/// enabled — patches one entity's instance slab on an edit instead of rebuilding
/// the whole wire buffer. The render layer selects indexed-storage or packed
/// arena storage from the active device's wire pipeline.
#[cfg(not(target_arch = "wasm32"))]
pub fn wire_gpu_patch_enabled() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    // On by default; `OCS_WIRE_GPU_PATCH=0` (or off / false / no) reverts to the
    // batched full-upload path as a kill-switch.
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("OCS_WIRE_GPU_PATCH").ok().as_deref(),
            Some("0") | Some("off") | Some("false") | Some("no")
        )
    })
}
#[cfg(target_arch = "wasm32")]
pub fn wire_gpu_patch_enabled() -> bool {
    true
}

/// Whether a view keeps its frame when only navigation starts or stops
/// (`OCS_NAV_KEEP_FRAME`). On by default; `0` (or off / false / no) draws the
/// views again on both, as before, for comparisons.
#[cfg(not(target_arch = "wasm32"))]
pub fn nav_keeps_frame() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("OCS_NAV_KEEP_FRAME").ok().as_deref(),
            Some("0") | Some("off") | Some("false") | Some("no")
        )
    })
}
#[cfg(target_arch = "wasm32")]
pub fn nav_keeps_frame() -> bool {
    true
}

impl Scene {
    /// The epoch of the last change to the drawing itself or to a record in it
    /// ([`Epochs::document_epoch`]), past what only came in since
    /// ([`Scene::show_arrived`]). A save compares this to tell whether it
    /// wrote what stands.
    pub fn drawing_epoch(&self) -> u64 {
        let drawn = match self.epochs.shown_of {
            Some((shown, drawing)) if shown == self.epochs.geometry_epoch => drawing,
            _ => self.epochs.geometry_epoch,
        };
        drawn.max(self.epochs.record_epoch)
    }
}

/// One viewport to render this frame — a camera, the screen rectangle it
/// occupies, and the render mode it draws with. The unified renderer
/// produces a `Vec<ViewportInstance>` for both layouts: a Model layout is
/// one full-canvas instance (or several tiled ones), a paper layout is one
/// instance per floating content viewport. The pipeline draws each in its
/// own scissor pass, so a single shader widget covers every case.
#[derive(Clone)]
pub struct ViewportInstance {
    /// Source viewport entity handle, or `Handle::NULL` for the implicit
    /// full-canvas Model view that has no backing entity yet.
    pub handle: Handle,
    /// Source Model-space tile index, or `None` for paper-layout viewports
    /// (they're identified by `handle` instead). Used as the cache key for
    /// `Scene::model_tile_wires_arc` so each pane reuses its own entry on
    /// camera moves instead of accumulating one per camera hash.
    pub tile_idx: Option<usize>,
    /// Screen rectangle (pixels, canvas-relative) this viewport fills.
    pub screen_rect: iced::Rectangle,
    pub camera: Camera,
    pub render_mode: document::entities::ViewportRenderMode,
    /// `true` when this is the viewport receiving cursor input.
    pub active: bool,
    /// `true` when this view's grid is switched on — drives `grid_views`, so the
    /// grid overlay enumerates the exact same sub-views (tile or floating
    /// viewport) the renderer does, instead of a parallel copy.
    pub grid_on: bool,
    /// This view's own snap and grid spacing, so each view draws its grid.
    pub spacing: ViewSpacing,
    /// `true` for the full-canvas paper "sheet" viewport — the layout's own
    /// view (paper-space entities, top-locked), the paper equivalent of the
    /// Model view. Floating content viewports overlay it.
    pub paper_sheet: bool,
    /// `true` for the second sheet pass, drawn after the content viewports:
    /// the paper-space entities that come after the first content viewport
    /// in draw order, so they cover what the viewports show.
    pub sheet_over: bool,
}

/// One pane of the Model-space tiled viewport layout: the normalized screen
/// rectangle it fills and the camera it last had. The active tile uses the
/// live `Scene::camera` (so orbit/pan/zoom drive it); inactive tiles keep a
/// snapshot here, swapped in when they become active.
#[derive(Clone)]
pub struct ModelTile {
    pub rect: iced::Rectangle,
    pub camera: Camera,
    /// Visual style for this tile alone — each pane carries its own so
    /// changing one tile's render mode never touches the others.
    pub render_mode: document::entities::ViewportRenderMode,
    /// Grid display + grid-snap for this viewport alone, round-tripped through
    /// its VPort entry. The app mirrors the *active* tile's pair into the live
    /// grid/snap toggles. (#121)
    pub grid_on: bool,
    pub snap_on: bool,
    /// Snap and grid spacing for this viewport alone, in the same VPort entry.
    pub spacing: ViewSpacing,
    /// The 2D lock of this viewport alone. The file does not store it.
    pub plan_lock: PlanLock,
    /// The point clouds this viewport does not show. The file does not store
    /// them.
    pub hidden_clouds: hidden_clouds::HiddenClouds,
    /// How this viewport shows its point clouds while they are aligned. The
    /// file does not store it.
    pub cloud_look: Arc<cloud_look::CloudLook>,
    pub geo_map: live_map::GeoMapMode,
}

/// The 2D lock (PLANLOCK) of one Model pane. The app applies it.
#[derive(Clone, Default)]
pub struct PlanLock {
    /// `None` until the app gives the pane its start state.
    pub on: Option<bool>,
    /// The last view seen on the drafting plane: put back when a command
    /// tilts it.
    pub plan_view: Option<Camera>,
    /// "Allow once": the view may leave the plane until it is back on it.
    pub allowed: bool,
    /// The camera generation the lock last checked.
    pub seen: u64,
}

/// Gap (pixels) between Model panes — the `pane_grid` spacing and the visible
/// divider width. The renderer derives tile rects through this same spacing so
/// the drawn viewports line up exactly with the pane_grid layout.
pub const TILE_DIVIDER_PX: f32 = 2.0;
/// Extra grab width around a Model-pane divider where its resize arrows
/// show (split across both sides).
pub const TILE_RESIZE_LEEWAY_PX: f32 = 6.0;

/// Minimum used until the viewport render-mode bar reports its natural width.
pub const MODEL_PANE_MIN_FALLBACK_PX: f32 = 50.0;

#[derive(Clone, Copy, Debug)]
pub enum NavPerfOp {
    Pan,
    Zoom,
    Rotate,
    /// A message that changed geometry before the next rendered frame.
    Edit,
}

impl NavPerfOp {
    pub(in crate::scene) fn label(self) -> &'static str {
        match self {
            Self::Pan => "pan",
            Self::Zoom => "zoom",
            Self::Rotate => "rotate",
            Self::Edit => "edit",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NavPerfSample {
    pub(in crate::scene) op: NavPerfOp,
    /// Message label that caused the sample.
    pub(in crate::scene) cause: &'static str,
    pub(in crate::scene) space: &'static str,
    pub(in crate::scene) mode: &'static str,
    pub(in crate::scene) started: iced::time::Instant,
    pub(in crate::scene) input_ms: f64,
    pub(in crate::scene) build_ms: f64,
}

#[derive(Clone)]
pub struct SceneLight {
    handle: Handle,
    /// Present when `color` must follow the current ByLayer color.
    color_layer: Option<String>,
    light_type: f32,
    position: [f64; 3],
    direction: [f32; 3],
    color: [f32; 3],
    intensity: f32,
    hotspot_cos: f32,
    falloff_cos: f32,
    attenuation_type: f32,
    attenuation_start: f32,
    attenuation_end: f32,
    cast_shadows: bool,
    shadow_softness: f32,
    shadow_map_size: u32,
    web_profile: [f32; 8],
    web_rotation: [f32; 3],
    web_enabled: bool,
}

/// One-shot presentation-cache refresh scope for REDRAW/REDRAWALL. Resolved to
/// concrete `ViewportInstance::instance_id`s at request time; `All` is the
/// superset and dominates. `Active` = current-input viewport (paper sheet in
/// paper space with nothing entered, D6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewportRefreshScope {
    Active,
    All,
}

/// Entity membership in document order, keyed by geometry epoch.
type BlockMembers = (u64, HashMap<Handle, Vec<Handle>>);

/// Changes up to which the entity → block indexes are patched, not rebuilt.
const ENTITY_BLOCK_MAP_PATCH_LIMIT: usize = 64;

/// What count mode colours: see [`Scene::count_display`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CountDisplay {
    pub counted: HashSet<Handle>,
    pub errors: HashSet<Handle>,
    pub color: [f32; 4],
    pub error_color: [f32; 4],
}

pub use ocs_session::{
    plot_transparency, StoredPageSetup, LayerWalkState, ObjectIsolationState, SelectionSet, Session, UndoRecording, Visibility,
};

/// Selected handles, picked segments, the selected-only annotation
/// highlight built for them and the dimmed other scale representations.
type AnnotationSelectedEntry = (
    HashSet<Handle>,
    HashMap<Handle, std::collections::BTreeSet<usize>>,
    HashMap<Handle, std::collections::BTreeMap<u32, [f64; 3]>>,
    Arc<Vec<WireModel>>,
    Arc<Vec<WireModel>>,
);

pub struct Scene {
    /// Per-drawing memos the scene keeps between frames (`DrawingMemos`).
    pub memos: Box<DrawingMemos>,
    /// The drawing session (`Session`).
    pub session: Box<Session>,
    /// How layouts made in this session are set up on first opening (`LayoutSetup`).
    pub layout_setup: LayoutSetup,
    /// What this session's annotation edits carry between commands (`AnnotationEdits`).
    pub annotation_edits: AnnotationEdits,
    /// What this session knows of its composite surfaces' rebuilds.
    pub composite_rebuilds: composite_surface::CompositeRebuilds,
    /// Corridors and profile views, by what they are made from.
    pub civil_follow: civil_follow::CivilFollow,
    /// The titles and scale bars that follow layout viewports.
    pub view_marks: view_marks::ViewMarks,
    /// The block editor, BEDIT (`BlockEdit`).
    pub block_edit: BlockEdit,
    /// The tables being edited (`TableEdit`).
    pub table_edit: TableEdit,
    /// The view scales the rasters are made for and their pending redraw (`RasterRefresh`).
    pub raster_refresh: RasterRefresh,
    /// Conservative hints of what the drawing holds (`ContentHints`).
    pub content_hints: ContentHints,
    /// How the scene turns the drawing into wires frame to frame (`Tessellation`).
    pub tessellation: Box<Tessellation>,
    /// The counters the caches key on (`Epochs`).
    pub epochs: Epochs,
    /// Which entities got other extended data that nothing in the program
    /// reads, by [`Epochs::document_epoch`]; see [`Scene::note_record_changes`].
    /// In order; only the last entry of an entity matters.
    record_journal: Vec<(u64, Handle)>,
    /// The length at which `record_journal` drops its outdated entries.
    record_journal_limit: usize,
    /// What the scene builds for each entity it draws beyond wires (`EntityModels`).
    pub models: Box<EntityModels>,
    /// How the scene draws what it shows (`DisplaySettings`).
    pub display_settings: DisplaySettings,
    /// The drawing's parametric state as the session keeps it (`Parametrics`).
    pub parametrics: Box<Parametrics>,
    /// What the view highlights beyond the selection (`Highlights`).
    pub highlights: Box<Highlights>,
    /// The map behind the drawing: what the plugins offer and what the view lacks (`LiveMap`).
    pub live_map: live_map::LiveMap,
    /// How the drawing is looked at: camera, tiles and panes (`ViewState`).
    pub view_state: Box<ViewState>,
    /// What commands and tools show before they change the drawing (`Previews`).
    pub previews: Box<Previews>,
    /// The caches the renderer and the pickers derive from the drawing;
    /// none of them is part of the drawing (`RenderCaches`).
    pub caches: Box<RenderCaches>,
    pub selection: std::rc::Rc<std::cell::RefCell<SelectionState>>,
}






/// Root entities a scene-graph walk visits (`Scene::content_walk_targets`).
type WalkTargets = Arc<rustc_hash::FxHashSet<Handle>>;



type LayerPickWires = std::sync::Weak<Vec<WireModel>>;
type LayerPickSender = iced::futures::channel::oneshot::Sender<LayerPickWires>;
pub type LayerPickReceiver = iced::futures::channel::oneshot::Receiver<LayerPickWires>;
type LayerPickDelivery = Box<std::sync::Mutex<Option<(LayerPickSender, LayerPickWires)>>>;




impl Scene {
    /// Whether lines are drawn at their lineweights on screen: the
    /// drawing's `$LWDISPLAY`, or the Options override for every drawing.
    pub fn lineweights_shown(&self) -> bool {
        self.display_settings.lineweights_always || self.session.lineweights_on_screen()
    }
}






/// The content of a table and the name of a change made to it, and the table
/// the change gave: `None` when it left the points as they are.
type DerivedPoints = ((u64, u64), Option<Arc<point_table::PointTable>>);


#[cfg(test)]
mod section_hint_tests;

impl Scene {
    pub fn new() -> Self {
        Self {
            memos: Box::new(DrawingMemos::new()),
            session: Box::new(Session::new()),
            layout_setup: LayoutSetup::new(),
            annotation_edits: AnnotationEdits::new(),
            composite_rebuilds: Default::default(),
            civil_follow: Default::default(),
            view_marks: Default::default(),
            block_edit: BlockEdit::new(),
            table_edit: TableEdit::new(),
            raster_refresh: RasterRefresh::new(),
            content_hints: ContentHints::new(),
            tessellation: Box::new(Tessellation::new()),
            epochs: Epochs::new(),
            record_journal: Vec::new(),
            record_journal_limit: RECORD_JOURNAL_ROOM,
            models: Box::new(EntityModels::new()),
            display_settings: DisplaySettings::new(),
            parametrics: Box::new(Parametrics::new()),
            highlights: Box::new(Highlights::new()),
            live_map: Default::default(),
            view_state: Box::new(ViewState::new()),
            previews: Box::new(Previews::new()),
            caches: Box::new(RenderCaches::new()),
            selection: std::rc::Rc::new(std::cell::RefCell::new(SelectionState::default())),
        }
    }

    /// The root drawing's geographic location (GEODATA), when it has one.
    /// Xref and paper-space GEODATA never become the scene CRS by handle order.
    pub fn geo_data(&self) -> Option<&document::objects::GeoData> {
        crate::catalog::crs::model_space_geo_data(&self.session.document)
    }

    pub fn refresh_object_data_cache(&mut self) {
        self.caches.object_data_cache = crate::entities::object_data::build_cache(&self.session.document);
    }

}

mod invalidation;

impl Scene {

}

mod layout_paper;

mod dependencies;
use dependencies::{DependencyTargets, SceneDependencyIndex};
mod resident_memo;
use resident_memo::{
    backing_gen, resident_memo_enabled, resident_patch_enabled, resident_touch, BlockSolidSnaps,
    ReclaimOnDecline,
};
pub use resident_memo::{
    MemoBacking, MemoHit, MemoRun, ParkedMemo, ResidentWireLayout, ResidentWireSet,
};
pub(crate) use resident_memo::InstancedFills;
mod interaction_candidates;
use interaction_candidates::{InteractionOverlayIndex, OverlayChanges};
mod solid_picks;
mod block_wires;
use block_wires::{
    entity_uses_block_cache, tess_memo_guard, tess_memo_guard_parts, TessellationContext,
};
pub use block_wires::{tessellate_entity, tessellate_entity_in};
mod draw_depth;
#[cfg(test)]
use draw_depth::{inserted_draw_depth_label, seed_draw_depth_entries};
pub use draw_depth::DrawDepthCache;
mod fill_lists;
use fill_lists::hatch_interaction_aabb;
mod image_lists;
mod mesh_lists;
use mesh_lists::{
    is_section_object, keep_section_positive, mesh_interaction_aabb, mesh_list, offset_mesh_lod_set,
    transform_block_mesh_lod_set,
};
#[cfg(test)]
use mesh_lists::LiveSection;
mod view_visibility;
mod object_visibility;
mod point_clouds;
pub use point_clouds::{is_locked_point_cloud, is_point_cloud};
mod extents;
use extents::{cluster_extent_from_centers, offset_centroid, offset_prep};
mod solid_snaps;
mod solid_display;
mod viewport_scales;
mod view_wires;
mod open_geometry;
pub use open_geometry::{
    build_derived_caches_impl, DerivedCaches, OpenGeometryProgress, PreparedOpenGeometry,
    PreparedSheet,
};
#[cfg(target_arch = "wasm32")]
pub use open_geometry::build_derived_caches;
#[cfg(not(target_arch = "wasm32"))]
pub use open_geometry::{
    build_derived_caches_deferring_solids, build_derived_caches_with_progress,
    prepare_open_geometry, prepare_open_geometry_with_sheet,
};
mod pending_meshes;
use pending_meshes::{deferrable_acis, split_open_meshes};
#[cfg(not(target_arch = "wasm32"))]
pub use pending_meshes::open_work;
#[cfg(test)]
use pending_meshes::split_by_size;
pub use pending_meshes::{
    build_deferred_mesh, DeferredMesh, DeferredMeshJob, EarlyBlockMesh, MeshBuildSettings,
};
mod block_caches;
mod raster_views;
mod active_space;
pub use active_space::{drop_layout_viewports, page_setup_uninitialized, write_layout_unopened};
mod wire_patch;
pub use wire_patch::{WireGpuPatch, WireIndexEdit};
use wire_patch::compose_wire_gpu_patches;
mod kept_lists;
mod state;
pub use state::{
    AnnotationEdits, BlockEdit, ConstraintLeftovers, ContentHints, DisplaySettings, DrawingMemos,
    EntityModels, Epochs, Highlights, LayoutSetup, Parametrics, Previews, RasterRefresh,
    RenderCaches, TableEdit, Tessellation, ViewState,
};
use state::{
    AtEpoch, FrozenFillKey, FrozenWiresLayout, HatchesByInsert, StyledHatches, ViewportFrozenWires,
};
mod review_notes;
mod scale_list;
mod view_spacing;
mod view_templates;

mod grip_snap;
pub use grip_snap::GripSnapCache;
mod resident_wires;
pub use resident_wires::IDLE_CPU_VIEW_BUDGET;

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// How many times this thread resolved a tessellation context.
    pub static TESSELLATION_CONTEXTS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

impl Scene {
    /// Background colour for the current layout (model vs paper).
    pub fn current_bg(&self) -> [f32; 4] {
        if self.session.current_layout != "Model" {
            self.view_state.paper_bg_color
        } else {
            self.view_state.bg_color
        }
    }
}

/// A selection box drawn right to left on the screen is a crossing, left to
/// right a window — for a dragged box and for two typed corners alike. A box
/// with no width on the screen (its corners within half a pixel across) is a
/// crossing too, as in the reference.
pub fn selection_box_crossing(anchor: iced::Point, current: iced::Point) -> bool {
    current.x < anchor.x + 0.5
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod section_tests;

#[cfg(test)]
mod journal_tests;

/// The associative families append their re-solved handles to a
/// `bump_entities` change list through one shared membership structure: each
/// handle is appended once, in family order, and a handle the edit already
/// named — or an earlier family appended — is never appended again.
#[cfg(test)]
mod associative_refresh_dedup_tests;

#[cfg(test)]
mod viewport_hidden_handles_tests;

/// Delta-undo round-trips: a recorded entity-only edit must be exactly
/// invertible (undo restores the pre-edit images) and re-appliable (redo
/// restores the post-edit images), including handle preservation and no
/// duplication of a re-inserted handle in its owning block record.
#[cfg(test)]
mod delta_undo_tests;

#[cfg(test)]
mod redraw_tests;

#[cfg(test)]
mod material_opacity_tests;

#[cfg(test)]
mod layout_cache_tests;

#[cfg(test)]
mod update_entities_batch_tests;

#[cfg(test)]
mod text_halo_tests;
#[cfg(test)]
mod viewport_edge_text_tests;

#[cfg(test)]
mod world_box_handle_tests;

/// The per-viewport wipeout cache must outlive an edit that cannot have moved
/// a mask, and must not outlive one that can.
#[cfg(test)]
mod wipeout_viewport_cache_tests;

#[cfg(test)]
mod block_incremental_invalidation;

// A test sets this to a function that panics; the next `add_entity` calls it
// when the entity is in the document and has no undo record and no display
// model yet: a stop in the middle of a change.
#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    pub static TEST_PANIC_AFTER_DOCUMENT_ADD: std::cell::Cell<Option<fn()>> =
        const { std::cell::Cell::new(None) };
}

/// A double-single coordinate (`hi` + `lo`) as one f64 point.
fn split_sum(hi: [f32; 3], lo: [f32; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| hi[i] as f64 + lo[i] as f64)
}

/// An f64 point as a double-single coordinate (`hi`, `lo`).
fn split_f64(point: [f64; 3]) -> ([f32; 3], [f32; 3]) {
    let hi = point.map(|v| v as f32);
    let lo = [0, 1, 2].map(|i| (point[i] - hi[i] as f64) as f32);
    (hi, lo)
}
