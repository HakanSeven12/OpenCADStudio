//! The groups of state a scene holds: caches, tessellation, view, previews,
//! highlights and edit sessions.

use super::*;

/// A value and the geometry epoch it stands at.
pub(super) type AtEpoch<T> = (u64, Arc<T>);
/// A value, the geometry epoch it stands at and the signature of the other
/// inputs it was built from.
pub(super) type AtEpochFor<T> = (u64, u64, Arc<T>);
/// Block, layout, and the signature of the layer walk the block is shown
/// through. A walk names no changed object, so a list kept without it would
/// still pass as current and leave the walked-out layers on screen.
pub(super) type FillKey = (Handle, String, u64);
/// A [`FillKey`] with [`Scene::paper_mask_sig`].
type MaskKey = (FillKey, u64);
/// Block, layout and the signature of the layers frozen in the viewport.
pub(super) type FrozenFillKey = (Handle, String, u64);
type FrozenImageKey = (Handle, u64);
/// Weak link to the fill list, and the host of each of its fills.
type FillHosts = (std::sync::Weak<Vec<HatchModel>>, Arc<Vec<Handle>>);
pub(super) type HatchesByInsert = HashMap<Handle, Vec<HatchModel>>;
type HandlesByHandle = HashMap<Handle, Vec<Handle>>;
type SharedHandles = Arc<HashSet<Handle>>;
/// The two corners of a box in world coordinates.
type WorldBox = (glam::DVec3, glam::DVec3);
type DisplayPlotStyles =
    HashMap<(String, String), Option<Arc<crate::catalog::plot_style::PlotStyleTable>>>;
type OffPlanHandles = ((u64, Handle), SharedHandles);
type OutlineViewKey = (Handle, Option<usize>);
type LastSdfText = (
    u64,
    (u64, u64),
    Arc<crate::scene::pipeline::text_set::TextSet>,
);
type GroupMembers = (Handle, Arc<Vec<Handle>>);
type GroupsSnapshot = (u64, bool, Arc<Vec<GroupMembers>>);
type ViewportInteractionSets = (
    u64,
    u64,
    Arc<rustc_hash::FxHashSet<Handle>>,
    Arc<rustc_hash::FxHashSet<Handle>>,
    u64,
);
type ViewWires = ((u64, u64), u64, WireSet);
type ReachedObjects = (std::sync::Weak<SceneDependencyIndex>, u64, SharedHandles);
type LateObjects = ((u64, usize), Arc<Vec<Handle>>, u64);
type WirePatchEntry = (u64, u64, Arc<WireGpuPatch>, bool);
type InteractionIndexEntry = (u64, usize, std::sync::Weak<Vec<WireModel>>, Arc<InteractionIndex>);
/// Block handle → (entity handle → sort handle).
type SortOrders = HashMap<Handle, HashMap<u64, u64>>;
type SelectionSummary = ((u64, u64, usize, usize), (u64, bool));
type PointCloudKey = (Handle, u64, u64, hidden_clouds::HiddenClouds, u64);
type PointCloudEntry = (
    (u64, u64),
    Option<crate::scene::model::point_cloud::ViewFocus>,
    Arc<crate::scene::model::point_cloud::PointCloudSet>,
);
type ViewRepReferences = (u64, Handle, Arc<Vec<(Handle, Handle)>>);
type ScaleHandles = ((u64, u64, usize), Arc<Vec<Handle>>);
type ExtensionDictionaries = ((u64, usize), HashMap<Handle, Option<Handle>>);
type StyledWireKey = (u64, String);
type StyledHatchKey = (u64, usize, usize, String, u32);
type StyledFillKey = (u64, String, u32, u64);
type ScalePickerRow = (String, f32, f64);
type ScalePickerList = (u64, f64, Option<bool>, String, Arc<Vec<ScalePickerRow>>);
type WalkCut = (u64, bool, Option<Arc<Vec<WireModel>>>);
type StubExpansion = (std::sync::Weak<Vec<WireModel>>, u64, u64, Arc<Vec<WireModel>>);

/// Per-drawing memos the scene keeps between frames: SDF text runs, hatch hosts, plot styles, the block visibility edit, whether annotations move wires, the centre-line source index and background images.
pub struct DrawingMemos {
    /// Cache of the gathered SDF text vertex list for one viewport, keyed on
    /// the wire-buffer content id. The glyph quads ride on each entity's wire
    /// (built by the tessellator); this caches the per-viewport gather so it is
    /// not re-walked every frame while the wire set is unchanged. Keyed on the
    /// wire content id so it re-gathers exactly when the wires (geometry or
    /// selection) change. See [`Scene::gather_text_verts`].
    /// Small map (not a single slot): a paper frame renders several wire
    /// sources (sheet + content viewports), each with its own stable content
    /// id — one slot would thrash between them every frame.
    pub(super) sdf_text_cache:
        RefCell<HashMap<u64, std::sync::Arc<crate::scene::pipeline::text_set::TextSet>>>,
    /// Layer visibility changes since a `block_epoch` (`from`, `to`, and the
    /// definitions they touched): a cache built at `from` is brought to `to`
    /// by rebuilding only those definitions, not all of them (#2696).
    pub(super) block_visibility_edits: Option<(u64, u64, HashSet<String>)>,
    /// For each `hatch_cache` entry, the top-level reference that draws each
    /// model (`Handle::NULL` for a fill drawn directly), index for index. Held
    /// with the list it describes, so an edit of one reference can replace
    /// just its fills instead of rebuilding every model.
    pub(super) hatch_hosts: RefCell<HashMap<FillKey, FillHosts>>,
    pub(super) display_plot_style_cache: RefCell<DisplayPlotStyles>,
    /// Cached per-epoch: does annotation scale actually change wire geometry?
    /// PSLTSCALE is handled by a per-viewport GPU uniform, so only real
    /// annotative entities require a scale-specific resident set.
    pub(super) annotation_affects_wires: std::cell::Cell<Option<(u64, bool)>>,
    /// The objects of a block that look different off the plan.
    pub(super) off_plan_handles: RefCell<Option<OffPlanHandles>>,
    /// The pictures and masks of views that see some at an angle.
    pub(super) facing: RefCell<off_plan::FacingLists>,
    /// The nonprint markers of the model view, by geometry epoch.
    pub(super) scene_markers: RefCell<Option<(u64, Arc<Vec<WireModel>>)>>,
    /// Whether a block definition holds an annotative member, by block epoch.
    pub(super) blocks_hold_annotative: RefCell<Option<(u64, Arc<HashSet<String>>)>>,
    /// Whether the annotation scale reaches any fill, by geometry epoch.
    pub(super) fills_follow_scale: std::cell::Cell<Option<(u64, bool)>>,
    /// Whether it reaches any solid or image, by block epoch.
    pub(super) solids_follow_scale: std::cell::Cell<Option<(u64, bool)>>,
    /// Blocks the annotation scale reaches (annotative, or holding such
    /// content at any depth), by block epoch.
    pub(super) scale_reaching_blocks: RefCell<Option<(u64, Arc<HashSet<String>>)>>,
    /// The last walk for fills placed through references, with what it was
    /// walked under: another viewport scale re-walks only the references the
    /// scale reaches (a full walk was ~70 ms on a large sheet set).
    pub(super) instanced_fills: RefCell<HashMap<u64, InstancedFills>>,
    /// Centre-line source → carrier lines. Built on first use and dropped
    /// whenever an entity or an association may have changed, so an ordinary
    /// edit neither walks every line nor parses its xdata.
    pub(super) associative_centerline_source_cache:
        RefCell<Option<crate::scene::centerline::CenterLineSourceIndex>>,
    /// The lines that follow another one, listed on the first edit after
    /// objects came or went.
    pub(super) following_lines: RefCell<Option<Vec<Handle>>>,
    /// Memoized background image resolution to avoid repeated filesystem probes on each render frame.
    pub(super) background_image_cache:
        RefCell<HashMap<String, Option<crate::scene::model::image_model::DecodedImage>>>,
}

impl DrawingMemos {
    pub(super) fn new() -> Self {
        Self {
            sdf_text_cache: RefCell::new(HashMap::default()),
            block_visibility_edits: None,
            hatch_hosts: RefCell::new(HashMap::default()),
            display_plot_style_cache: RefCell::new(HashMap::default()),
            annotation_affects_wires: std::cell::Cell::new(None),
            off_plan_handles: RefCell::default(),
            facing: RefCell::default(),
            scene_markers: RefCell::new(None),
            blocks_hold_annotative: RefCell::new(None),
            fills_follow_scale: std::cell::Cell::new(None),
            solids_follow_scale: std::cell::Cell::new(None),
            scale_reaching_blocks: RefCell::new(None),
            instanced_fills: RefCell::new(HashMap::default()),
            associative_centerline_source_cache: RefCell::new(None),
            following_lines: RefCell::new(None),
            background_image_cache: RefCell::new(HashMap::default()),
        }
    }
}

/// How layouts made in this session are set up on first opening: which have
/// not been opened yet, and the plot style table their page setup takes.
#[derive(Clone)]
pub struct LayoutSetup {
    /// Layouts created in this session and not opened yet: the first time
    /// one opens it gets the LAYOUTCREATEVIEWPORT viewport.
    pub unopened_layouts: std::collections::HashSet<String>,
    /// The plot style table a layout's page setup takes when it is
    /// initialized on first opening.
    pub new_layout_plot_style: String,
    /// LAYOUTCREATEVIEWPORT: a layout opened for the first time gets a
    /// viewport.
    pub create_viewport: bool,
}

impl LayoutSetup {
    pub(super) fn new() -> Self {
        Self {
            unopened_layouts: Default::default(),
            new_layout_plot_style: String::new(),
            create_viewport: true,
        }
    }
}

/// What this session's annotation edits carry between commands: the last
/// dimension a chain may continue, the dimension variables typed at the
/// command line, and the notices about centre objects an edit detached.
pub struct AnnotationEdits {
    /// Last chain-compatible dimension created this session.
    /// Never reconstructed from loaded file handles.
    pub last_created_dimension: Option<Handle>,
    /// Dimension variables typed at the command line (DIMSCALE, DIMDEC, …):
    /// overrides of the named current dimension style that new dimensions
    /// take. Dropped once another style is current.
    pub dim_overrides: Option<(String, Vec<(i16, document::xdata::XDataValue)>)>,
    /// Messages for the command line about centre objects an edit just
    /// detached from their sources; the app prints and clears them.
    pub center_notices: Vec<String>,
}

impl AnnotationEdits {
    pub(super) fn new() -> Self {
        Self {
            last_created_dimension: None,
            dim_overrides: None,
            center_notices: Vec::new(),
        }
    }
}

/// The block editor (BEDIT): the block record being edited, if any, and how
/// its constraint status is shown.
pub struct BlockEdit {
    pub block_constraint_status_mode: bool,
    pub(super) block_constraint_status_colors: [String; 4],
    pub(super) constraint_status_suppressed: std::cell::Cell<bool>,
    /// When `Some`, the active space is a BEDIT block editor (issue #261):
    /// rendering, picking and new-entity ownership are scoped to this block
    /// record's handle instead of the layout's, so only the block's own
    /// (block-local) entities are drawn and edited. `current_layout` stays
    /// "Model" so the rest of the Model-vs-paper code keeps model behaviour.
    pub block_edit_block: Option<Handle>,
}

impl BlockEdit {
    pub(super) fn new() -> Self {
        Self {
            block_edit_block: None,
            block_constraint_status_mode: false,
            block_constraint_status_colors: ["8".into(), "2".into(), "3".into(), "1".into()],
            constraint_status_suppressed: std::cell::Cell::new(false),
        }
    }
}

/// The tables being edited: the fill grip being dragged, the cells it copied
/// from fields, the cell open in the in-place editor, and the tables whose
/// stored cell geometry the next save marks out of date.
pub struct TableEdit {
    /// The table whose fill grip is being dragged: its picked range stays
    /// drawn over the grip preview that hides it.
    pub table_fill_drag: Option<Handle>,
    /// The cells the table fill being dragged copied from field cells, made
    /// fields again when the drag is committed.
    pub table_fill_fields: Option<(Handle, Vec<crate::entities::table::FillPair>)>,
    /// The table whose cell is open in the in-place editor: the editor's
    /// picture hides it, but its row and column labels stay drawn.
    pub table_cell_editing: Option<Handle>,
    /// Tables added or changed since the drawing was opened or last saved:
    /// their stored cell geometry is marked out of date (flag 7) in the
    /// next save.
    pub(super) tables_modified: HashSet<Handle>,
}

impl TableEdit {
    pub(super) fn new() -> Self {
        Self {
            table_fill_drag: None,
            table_fill_fields: None,
            table_cell_editing: None,
            tables_modified: HashSet::default(),
        }
    }
}

/// The view scales the underlay and OLE rasters are made for, and the raster
/// redraw a zoom step hands to a worker (`raster_reseed`).
pub struct RasterRefresh {
    /// The view scale the rasters of the underlays of model space are made
    /// for: the model view's, or with a sheet in view that of its viewports
    /// (`sheet_model_view`).
    pub(super) underlay_scale: raster_scale::RasterScale,
    /// The view scale of the current layout, which its OLE pictures and the
    /// underlays on its sheet are made for.
    pub(super) ole_scale: raster_scale::RasterScale,
    /// The rasters a zoom step asks a worker to draw (`raster_reseed`).
    pub(super) pending_reseed: Option<raster_reseed::ReseedJob>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) viewport_rasters: HashMap<Handle, viewport_rasters::ViewportRasters>,
    /// Rasters `apply_reseed` just took: the bump it makes does not draw them
    /// again.
    pub(super) fresh_images: HashSet<Handle>,
    /// Region-decoded images whose clip boundary alone was edited
    /// (`Scene::note_clip_edit`): the next bump cuts the picture shown and
    /// leaves reading the part now in view to a worker.
    pub(super) recut_images: HashSet<Handle>,
    /// Handles of the OLE frames and underlays, in `entities()` order, for
    /// the `geometry_epoch` they were found at (`raster_source_handles`).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) raster_sources: std::cell::RefCell<Option<(u64, Vec<Handle>)>>,
    /// Shared copies of OLE frames handed to raster workers, each with the
    /// `geometry_epoch` it was taken at (`shared_ole`).
    pub(super) ole_shares: std::cell::RefCell<HashMap<Handle, (u64, Arc<document::entities::Ole2Frame>)>>,
    /// The view scale the surfaces drawn with less detail were last checked
    /// at, and the contour step each was drawn with then.
    pub(super) surface_view_scale: Option<u32>,
    pub(super) surface_steps: HashMap<Handle, u64>,
    /// Whether the drawing holds region-decoded images, for the
    /// `geometry_epoch` it was found at (`has_region_images`).
    pub(super) region_images: std::cell::Cell<Option<(u64, bool)>>,
}

impl RasterRefresh {
    /// Drops the lists of raster sources found for the current geometry
    /// epoch, so the next zoom step finds them again.
    pub(super) fn forget_sources(&self) {
        self.region_images.set(None);
        *self.raster_sources.borrow_mut() = None;
    }

    pub(super) fn new() -> Self {
        Self {
            underlay_scale: raster_scale::RasterScale::default(),
            ole_scale: raster_scale::RasterScale::default(),
            pending_reseed: None,
            #[cfg(not(target_arch = "wasm32"))]
            viewport_rasters: HashMap::default(),
            fresh_images: HashSet::default(),
            recut_images: HashSet::default(),
            raster_sources: std::cell::RefCell::new(None),
            ole_shares: std::cell::RefCell::new(HashMap::default()),
            surface_view_scale: None,
            surface_steps: HashMap::default(),
            region_images: std::cell::Cell::new(None),
        }
    }
}

/// Conservative hints of what the drawing holds (associative centres, dimension
/// associations, underlays, OLE frames, 3D faces, section objects, tables):
/// unknown until scanned, so the passes that need one skip most drawings.
pub struct ContentHints {
    /// Conservative association hint: unknown until scanned, then updated from
    /// changed entities. Retaining `true` after deletion only costs an extra scan.
    pub(super) has_associative_centers: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any DIMASSOC dimension association exists.
    /// Unknown until scanned; creating one sets it, and a coarse structural
    /// change re-opens the question. Lets most drawings skip the per-edit
    /// `document.objects` scan in `refresh_associative_dimensions`.
    pub(super) has_dimension_associations: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any Underlay entities exist in the document.
    pub has_underlays: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any OLE2FRAME entities exist in the document.
    pub has_ole_frames: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any Face3D entities exist in the document.
    pub has_face3d: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any section object exists in the
    /// document. The live-section lookup runs on every resident patch.
    pub(super) has_section_objects: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any table exists in the document. The
    /// table-cell pick runs on every click.
    pub(super) has_tables: std::cell::Cell<Option<bool>>,
    /// Whether the drawing holds a point cloud definition, for the
    /// (`geometry_epoch`, object count) it was found at: the answer walks
    /// every object and the point cloud passes ask on every frame (#3992).
    pub(super) point_cloud_definition: std::cell::Cell<Option<(u64, usize, bool)>>,
}

impl ContentHints {
    pub(super) fn new() -> Self {
        Self {
            has_associative_centers: std::cell::Cell::new(None),
            has_dimension_associations: std::cell::Cell::new(None),
            has_underlays: std::cell::Cell::new(None),
            has_ole_frames: std::cell::Cell::new(None),
            has_face3d: std::cell::Cell::new(None),
            has_section_objects: std::cell::Cell::new(None),
            has_tables: std::cell::Cell::new(None),
            point_cloud_definition: std::cell::Cell::new(None),
        }
    }
}

/// How the scene turns the drawing into wires frame to frame: the resident
/// wire sets and their memo, the complex-linetype atlases, the geometry
/// journal the incremental patches read, the GPU patch, the interaction
/// index bookkeeping and the last tessellation's timings.
pub struct Tessellation {
    /// The step of scale the outlines of highlighted solids were last built
    /// for in each view (its viewport handle and model tile; see
    /// `outline_detail`). A view that is being zoomed keeps its step until
    /// it rests.
    pub(super) outline_steps: RefCell<HashMap<OutlineViewKey, Option<i32>>>,
    /// Per wire-source `(geometry_epoch, draw_depth_generation, gathered text)` of the most recent
    /// SDF-text build. When a new content id misses the cache but the journal
    /// shows no text-bearing entity changed since that epoch, the same glyphs
    /// are reused instead of re-walking every wire — an edit on plain geometry
    /// never rebuilds the text. Keyed by the render source (sheet / tile /
    /// content viewport / implicit view): a paper frame gathers several wire
    /// sets in one frame, and a single slot handed the sheet's glyphs to the
    /// content viewports, hiding every model-space text entity (#403).
    pub(super) last_sdf_text: RefCell<HashMap<u64, LastSdfText>>,
    /// Lazily rebuilt snapshot of every selectable group's member list, keyed
    /// by `(groups_epoch, PICKSTYLE group bit)`. Group-selection expansion used
    /// to scan ALL document objects on every pointer move, box-preview tick and
    /// rendered frame; with the snapshot those walk only the groups.
    pub(super) groups_snapshot: RefCell<Option<GroupsSnapshot>>,
    /// Cached per-frame `ViewportData` interaction sets (bit-encoded
    /// `(selection_generation, hover_generation)` keys → selected handles,
    /// hover handles, selected signature). Building them used to clone the
    /// selected set, expand the hover set and hash the selection on EVERY
    /// rendered frame per viewport — idle CPU that scaled with the selection
    /// size even when nothing moved. The two generations cover every input:
    /// selection mutations, sub-segment picks and table-cell picks all bump
    /// the selection generation; hover sets bump the hover one.
    pub(super) viewport_interaction_sets: RefCell<Option<ViewportInteractionSets>>,
    /// Cached tessellation of all visible entity wires for the current layout.
    /// Keyed by `(geometry_epoch, camera_generation)` so a camera change
    /// invalidates the cull-dependent wire list as well as a geometry change.
    /// Uses `Arc` so `build_primitive()` avoids a full Vec clone during navigation.
    /// The middle `u64` is the set's [`WIRE_CONTENT_GEN`] content id.
    pub(super) wire_cache: RefCell<Option<ViewWires>>,
    /// Latest large source requested for off-thread preparation. A matching
    /// cache miss returns no candidates temporarily instead of scanning the
    /// entire scene on the UI thread.
    pub(super) interaction_index_pending_key: std::cell::Cell<Option<(u64, usize)>>,
    pub(super) layer_pick_source: RefCell<Option<(u64, LayerPickSender)>>,
    /// Geometry-journal replay for the overlay base, keyed on (base epoch,
    /// geometry epoch, space key). Pointer moves consult the overlay base
    /// several times per gesture; replay the journal once per key instead
    /// of once per consult.
    pub(super) interaction_overlay_changes: RefCell<Option<OverlayChanges>>,
    /// Pending REDRAW force set, keyed by viewport `instance_id`. Populated by
    /// `request_refresh` and drained per-id by `refresh_consume` from whichever
    /// builder owns that instance. Never touches geometry_epoch/block_epoch.
    pub(super) pending_refresh: std::cell::RefCell<rustc_hash::FxHashSet<u64>>,
    /// Wall time (ms) of the most recent wire re-tessellation
    /// on a wire-cache miss in `model_tile_wires_arc` / `paper_sheet_wires_arc`.
    /// Stays at the last value while the cache is hit (idle pan/zoom on a warm
    /// cache reads ~0). Surfaced by the frame-budget HUD (Phase 5.3).
    pub last_tess_ms: std::cell::Cell<f32>,
    /// Wire count produced by that most recent re-tessellation.
    pub last_tess_wires: std::cell::Cell<usize>,
    /// Content id ([`WIRE_CONTENT_GEN`]) of the Model wire set returned by the
    /// most recent `model_tile_wires_arc` call — stamped when the static set is
    /// (re)built, otherwise the held value. `build_primitive` reads it right
    /// after the call to gate GPU wire re-upload. 0 = none yet.
    pub last_model_wire_gen: std::cell::Cell<u64>,
    /// Minimum protected resident-wire count during transient off-screen layout
    /// switches so capturing another layout cannot evict live viewports.
    pub transient_prune_floor: std::cell::Cell<usize>,
    /// SDF glyph-atlas generation this scene's caches were built against.
    /// When the atlas grows or re-bakes, every cached glyph quad (resident
    /// sets, block caches, projected viewport copies) addresses the wrong
    /// tile; `update` compares against the live generation and rebuilds.
    pub last_atlas_generation: std::cell::Cell<u64>,
    /// Unified static-hold wire cache — ONE infrastructure for EVERY space
    /// (Model tiles, BEDIT block editor, the paper sheet block, and paper
    /// content viewports): the FULL, un-culled, LOD-free tessellation per
    /// `(block, ambient bg, anno scale, vp-frozen set)` key, held resident and
    /// reused for every camera. Each entry carries a stable
    /// [`WIRE_CONTENT_GEN`] id so the GPU upload gate and `render_signature`
    /// can tell "same content" from "changed" — no per-frame re-upload and no
    /// camera-keyed re-tessellation anywhere. Rebuilt per key when
    /// `geometry_epoch` changes; stale entries evicted on insert.
    #[allow(clippy::type_complexity)]
    pub(super) resident_wire_sets: RefCell<HashMap<u64, ResidentWireSet>>,
    pub(super) idle_wire_charge: RefCell<Option<resident_wires::IdleWireCharge>>,
    /// The plain wires' geometry of each object whose walked complex linetypes
    /// follow the scale ([`WireModel::follows_scale`]), from its last
    /// tessellation. Every viewport's set tessellates such an object again,
    /// and the shared base holds it too: the wires that come out the same
    /// share this geometry instead of a copy per set. Weak, so a geometry no
    /// set holds any more is not kept for this.
    pub(super) walk_plain_geoms: RefCell<HashMap<Handle, Vec<std::sync::Weak<WireGeom>>>>,
    pub(super) model_view_wires: RefCell<Option<resident_wires::ModelViewWires>>,
    /// The wires of the views that do not look straight down, newest last.
    pub(super) off_plan_wires: RefCell<Vec<off_plan::OffPlanWires>>,
    /// Set while wires of such a view are made.
    pub(super) off_plan: std::cell::Cell<bool>,
    /// Cached `selected ∪ hover` handle set for the GPU xray overlay, keyed by
    /// `selection_generation`. Rebuilt only when the selection changes so
    /// `build_primitive` doesn't clone the set every frame.
    /// Per-entity tessellation memo for the culled Model render path (Phase
    /// 2.2). Maps a top-level handle to its already-tessellated wires so a
    /// single-entity edit re-tessellates only the changed entity and reuses the
    /// rest, instead of re-running the whole model. Keyed implicitly by
    /// `tess_memo_guard` (tol / view / anno / offset / bg); a guard mismatch
    /// (zoom, layout, …) clears it. `bump_geometry` clears it (structural
    /// change); `mark_entity_dirty` drops one handle (incremental edit).
    pub(super) tess_memo: RefCell<slot_table::MemoRuns>,
    /// Hash of the tessellation parameters `tess_memo` was built under. When
    /// the current call's parameters differ, the memo is stale and cleared.
    pub(super) tess_memo_guard: std::cell::Cell<u64>,
    /// Camera-independent model tessellation, separate from the culled memo.
    pub(super) resident_tess_memo: RefCell<slot_table::MemoRuns>,
    /// The resident set `resident_tess_memo`'s `InSet` runs read from.
    pub(super) resident_memo_backing: RefCell<MemoBacking>,
    /// Set while `resident_wires_for` assembles a set that will become the
    /// memo's backing; new runs then go straight into it (`Pending`).
    pub(super) building_resident_set: std::cell::Cell<bool>,
    /// Told how much of a resident set is tessellated (0..=1000) while a
    /// drawing opens. `None` afterwards.
    pub(super) open_progress: RefCell<Option<OpenGeometryProgress>>,
    /// How complex linetypes are walked in the viewport whose resident set is
    /// being read or built. `None` outside one, or where nothing depends on it.
    pub(super) viewport_complex_lt: std::cell::Cell<Option<viewport_walk::ViewportLt>>,
    /// Set while the scale-free base set is read or built
    /// ([`Scene::model_base_wires`]): the objects the annotation scale
    /// reaches, left out of it (each view draws them from its own overlay).
    pub(super) base_exclude: RefCell<Option<Arc<HashSet<Handle>>>>,
    /// `base_exclude`'s set, by the dependency index it was read from.
    /// Keyed also by [`Scene::base_fade_sources`]' signature.
    pub(super) base_reached: RefCell<Option<ReachedObjects>>,
    /// [`Scene::late_scale_objects`], by the geometry epoch and the number of
    /// objects edited since the dependency index was built.
    pub(super) base_late: RefCell<LateObjects>,
    /// The signature a base set's key mixes for `base_exclude`; its family
    /// key mixes only the annotation part, so a base of another lock set is
    /// derived from this one.
    pub(super) base_exclude_sig: std::cell::Cell<u64>,
    pub(super) base_family_sig: std::cell::Cell<u64>,
    /// The faded objects of the previous and the current base, which a base
    /// derived across a lock change re-gates.
    pub(super) base_fade_handles: RefCell<(SharedHandles, SharedHandles)>,
    /// What each viewport's complex linetypes are baked at. It stays put
    /// while the view moves, so a wheel tick doesn't rebuild the resident set.
    pub(super) viewport_complex_lt_baked: RefCell<HashMap<Handle, viewport_walk::ViewportLtBake>>,
    /// The walks a worker makes for viewports at rest at a new scale, by
    /// viewport ([`Scene::make_walks_ahead`]), and the one that asked last.
    pub(super) walks_ahead: RefCell<HashMap<Handle, viewport_walk::WalksAhead>>,
    pub(super) walks_wanted: std::cell::Cell<Option<(Handle, viewport_walk::ViewportLtBake)>>,
    /// The resident set each viewport was last drawn from.
    pub(super) viewport_sets: RefCell<HashMap<Handle, viewport_walk::ViewportSet>>,
    /// [`viewport_walk::WALKS_AHEAD_POINTS`], which a test lowers.
    pub(super) walks_ahead_points: std::cell::Cell<usize>,
    /// Set while a plot reads a viewport's set: its complex linetypes are
    /// walked at the current scale, with no pixel to leave a pattern under.
    pub(super) complex_lt_plot: std::cell::Cell<bool>,
    /// Set while a plot's lines and texts are gathered ([`Scene::plotting`]).
    pub(super) plotting: std::cell::Cell<bool>,
    /// Annotation, background and viewport signature.
    pub(super) resident_tess_guard: std::cell::Cell<u64>,
    /// The draw-depth generation both memos were filled under: see
    /// [`Scene::drop_memos_for_moved_depths`].
    pub(super) memo_depth_generation: std::cell::Cell<u64>,
    /// The same, by part ([`tess_memo_guard_parts`]): a change of only the
    /// annotation scale or the background drops just the runs depending on
    /// it, so switching between Model and a layout keeps the rest.
    pub(super) resident_tess_guard_parts: std::cell::Cell<Option<(u64, u64, u64)>>,
    /// The SDF atlas generation the resident memo's text was built under.
    pub(super) resident_tess_atlas: std::cell::Cell<u64>,
    /// The same for `tess_memo`.
    pub(super) tess_memo_atlas: std::cell::Cell<u64>,
    /// The complex-linetype factor ([`Scene::viewport_complex_lt_guard`]) the
    /// resident memo's complex-linetype runs were built under.
    pub(super) resident_tess_complex_lt: std::cell::Cell<u64>,
    /// The same for `tess_memo`.
    pub(super) tess_memo_complex_lt: std::cell::Cell<u64>,
    /// The resident memo built under the other background (the Model view's
    /// while a sheet is shown, or the reverse), parked instead of dropped.
    pub(super) parked_resident_memo: RefCell<Option<Box<ParkedMemo>>>,
    /// Bumped wherever the resident memo loses runs past the geometry
    /// journal: a memo parked before such a drop is not taken back.
    pub(super) resident_memo_drops: std::cell::Cell<u64>,
    /// Per-mutation delta journal: which handles changed on each `geometry_epoch`
    /// bump. Bounded ring ([`GEOMETRY_JOURNAL_CAP`]); a derived cache replays the
    /// entries past its last-synced epoch and patches per-handle instead of
    /// re-walking the whole document. See [`Scene::replay_since`].
    pub(super) geometry_deltas: RefCell<std::collections::VecDeque<GeometryDelta>>,
    /// Before-category hints staged by erase/history immediately before the
    /// entity disappears, then consumed by the matching geometry delta.
    pub(super) pending_removed_categories: RefCell<HashMap<Handle, u16>>,
    /// Highest epoch whose delta has been evicted from the ring. A consumer
    /// synced older than this can't be caught up incrementally → full rebuild.
    pub(super) geometry_journal_floor: std::cell::Cell<u64>,
    /// Count of resident-set rebuilds served by the incremental patch rather than
    /// a full re-tessellation. Diagnostics + a hook for the oracle test to prove
    /// the fast path is actually exercised (not silently always falling back).
    pub(super) resident_patch_hits: std::cell::Cell<u64>,
    /// Count of resident sets that were assembled whole, because no patch
    /// could bring the kept set up to date. With `resident_patch_hits` it
    /// tells a test how a step updated the display.
    pub(super) resident_full_builds: std::cell::Cell<u64>,
    /// Count of entities the incremental patch has tessellated, whether it
    /// then went in or declined: what a declined patch cost before the full
    /// build did the work again.
    pub(super) resident_patch_tessellated: std::cell::Cell<u64>,
    /// Handoff for the GPU wire arena (`OCS_WIRE_GPU_PATCH`): when the MODEL
    /// resident set was brought up to date by an incremental patch, this records
    /// `(prev_gen, new_gen, changed handles)` so the render layer can patch just
    /// those entities' instance slabs instead of re-uploading every wire. The
    /// render layer matches `new_gen` against the viewport's content id and
    /// `prev_gen` against what the GPU currently holds; a mismatch just rebuilds.
    ///
    /// Keyed by the viewport whose resident set it belongs to. It used to be a
    /// single slot, and on a paper layout with two content viewports that was
    /// the whole reason dragging was slow: each viewport's full rebuild
    /// cleared the other's pending handoff, so neither ever had one, every
    /// `arena-base` test failed, and every dragged pointer move paid a full
    /// ~90 ms `arena-build` per viewport instead of an in-place patch. The
    /// sets are independent and already carry their own generations, so they
    /// get their own entries.
    pub(super) model_wire_gpu_patch: RefCell<HashMap<Option<Handle>, WirePatchEntry>>,
    /// Patches for viewport sets with frozen layers left out, by the
    /// derived content id they lead to: `(base id, patch)`.
    pub(super) frozen_wire_gpu_patch: RefCell<HashMap<u64, (u64, Arc<WireGpuPatch>)>>,
}

impl Tessellation {
    pub(super) fn new() -> Self {
        Self {
            outline_steps: RefCell::new(HashMap::default()),
            last_sdf_text: RefCell::new(HashMap::default()),
            groups_snapshot: RefCell::new(None),
            viewport_interaction_sets: RefCell::new(None),
            wire_cache: RefCell::new(None),
            interaction_index_pending_key: std::cell::Cell::new(None),
            layer_pick_source: RefCell::new(None),
            interaction_overlay_changes: RefCell::new(None),
            pending_refresh: std::cell::RefCell::new(rustc_hash::FxHashSet::default()),
            last_tess_ms: std::cell::Cell::new(0.0),
            last_tess_wires: std::cell::Cell::new(0),
            last_model_wire_gen: std::cell::Cell::new(0),
            transient_prune_floor: std::cell::Cell::new(0),
            last_atlas_generation: std::cell::Cell::new(crate::scene::text::sdf_atlas::generation()),
            resident_wire_sets: RefCell::new(HashMap::default()),
            idle_wire_charge: RefCell::new(None),
            walk_plain_geoms: RefCell::new(HashMap::default()),
            model_view_wires: RefCell::new(None),
            off_plan_wires: RefCell::default(),
            off_plan: std::cell::Cell::new(false),
            tess_memo: RefCell::new(Default::default()),
            tess_memo_guard: std::cell::Cell::new(0),
            resident_tess_memo: RefCell::new(Default::default()),
            resident_memo_backing: RefCell::new(MemoBacking::default()),
            building_resident_set: std::cell::Cell::new(false),
            open_progress: RefCell::new(None),
            viewport_complex_lt: std::cell::Cell::new(None),
            base_exclude: RefCell::new(None),
            base_reached: RefCell::new(None),
            base_late: RefCell::new(Default::default()),
            base_exclude_sig: std::cell::Cell::new(0),
            base_family_sig: std::cell::Cell::new(0),
            base_fade_handles: RefCell::new(Default::default()),
            viewport_complex_lt_baked: RefCell::new(HashMap::default()),
            walks_ahead: RefCell::default(),
            walks_wanted: std::cell::Cell::new(None),
            viewport_sets: RefCell::default(),
            walks_ahead_points: std::cell::Cell::new(viewport_walk::WALKS_AHEAD_POINTS),
            complex_lt_plot: std::cell::Cell::new(false),
            plotting: std::cell::Cell::new(false),
            resident_tess_guard: std::cell::Cell::new(0),
            memo_depth_generation: std::cell::Cell::new(0),
            resident_tess_guard_parts: std::cell::Cell::new(None),
            resident_tess_atlas: std::cell::Cell::new(0),
            tess_memo_atlas: std::cell::Cell::new(0),
            resident_tess_complex_lt: std::cell::Cell::new(0),
            parked_resident_memo: RefCell::new(None),
            resident_memo_drops: std::cell::Cell::new(0),
            tess_memo_complex_lt: std::cell::Cell::new(0),
            geometry_deltas: RefCell::new(std::collections::VecDeque::new()),
            pending_removed_categories: RefCell::new(HashMap::default()),
            geometry_journal_floor: std::cell::Cell::new(0),
            resident_patch_hits: std::cell::Cell::new(0),
            resident_full_builds: std::cell::Cell::new(0),
            resident_patch_tessellated: std::cell::Cell::new(0),
            model_wire_gpu_patch: RefCell::new(HashMap::default()),
            frozen_wire_gpu_patch: RefCell::new(HashMap::default()),
        }
    }
}

/// The counters the caches key on: the camera generation and the geometry,
/// projection, block, group, layout, scale and UCS epochs, the draw-depth
/// generation, and the render id with its lifetime token.
pub struct Epochs {
    pub camera_generation: u64,
    /// Incremented whenever geometry-affecting state changes (entities, selection,
    /// preview wires, layer visibility, layout). The GPU pipeline uses this to
    /// skip re-uploading unchanged geometry buffers every frame.
    pub geometry_epoch: u64,
    /// Last uninterrupted run of camera-only edits in a floating viewport.
    /// (latest geometry epoch, moved viewport, epoch before the run).
    viewport_motion: Option<(u64, Handle, u64)>,
    /// The geometry epoch [`Scene::show_arrived`] raised, and the epoch of
    /// the drawing it shows.
    pub(super) shown_of: Option<(u64, u64)>,
    /// Advanced, from the same counter, by a change to extended data that
    /// nothing in the program reads. Whoever draws ignores it; whoever asks
    /// whether the document changed uses [`Epochs::document_epoch`].
    pub(super) record_epoch: u64,
    /// Geometry epoch represented by the model bounds cached on the live
    /// camera. Projection and orientation changes refresh those bounds through
    /// the same filtered fit path when this falls behind `geometry_epoch`.
    pub(super) projection_bounds_epoch: std::cell::Cell<u64>,
    /// Separate epoch for the (expensive) block-definition tessellation cache.
    /// Bumped together with `geometry_epoch` by `bump_geometry`, but NOT by
    /// `bump_geometry_no_blocks` — so edits that provably can't change any
    /// block definition (drawing a top-level entity, grip-moving an
    /// entity/insert) re-tessellate only the visible wires (~baseline cost)
    /// instead of rebuilding every block defn (the edit-time spike).
    pub block_epoch: u64,
    /// Process-wide identity of this scene, so that viewports of different
    /// documents sharing the renderer keep separate GPU slots (#2304).
    pub(super) render_id: u64,
    pub(super) render_lifetime: Arc<()>,
    /// Bumped whenever a group object is created, edited, or removed, and by
    /// undo / redo (which can restore any of them). Invalidates
    /// [`Scene::groups_snapshot`] so the next rollover sees the new groups.
    pub groups_epoch: u64,
    /// Bumped whenever a selection set saved by name is written, renamed or
    /// deleted, and by undo / redo. The Selection Sets palette keys its rows
    /// on it.
    pub named_selections_epoch: u64,
    /// Bumped when a full draw-order rebuild can move existing depths.
    /// Cached uploads compare it before reusing baked depth values.
    pub(super) draw_depth_generation: std::cell::Cell<u64>,
    /// The geometry epoch at which existing depths last moved. The journal
    /// does not name such a rebuild when additions alone caused it.
    pub(super) draw_depths_moved_epoch: std::cell::Cell<u64>,
    /// [`draw_depth_entry_print`] summed over the depths now served, for
    /// model content (every block but the sheets) and for the sheets (every
    /// block but model space), kept through incremental patches. A full
    /// rebuild that hands back the same depths for one keeps its generation
    /// in `draw_depth_side_generations`, so nothing baked with them rebuilds:
    /// a viewport made on a sheet no longer rebuilt every viewport's model.
    pub(super) draw_depth_prints: std::cell::Cell<[u64; 2]>,
    pub(super) draw_depth_side_generations: std::cell::Cell<[u64; 2]>,
    /// Bump on any Layout object insert/remove/rename/reorder.
    pub(super) layout_epoch: u64,
    /// Bump on any annotation-scale list mutation.
    pub(super) scale_epoch: u64,
    /// Bump on any named-UCS table mutation (UCS SAVE / DELETE / RENAME,
    /// record-API patch, file-open, undo Full-swap).
    pub(super) ucs_epoch: u64,
}

impl Epochs {
    pub(super) fn record_viewport_motion(&mut self, previous: u64, moved: Handle) {
        let start = match self.viewport_motion {
            Some((last, handle, start)) if last == previous && handle == moved => start,
            _ => previous,
        };
        self.viewport_motion = Some((self.geometry_epoch, moved, start));
    }

    /// The other floating viewports still show exactly the same model.
    /// Any intervening edit, including a change to a dependent entity,
    /// ends reuse without needing to inspect or retain the change journal.
    pub(super) fn viewport_frame_epoch(&self, viewport: Handle) -> u64 {
        match self.viewport_motion {
            Some((last, moved, start)) if last == self.geometry_epoch && moved != viewport => start,
            _ => self.geometry_epoch,
        }
    }

    /// Advances with every change to the document, drawn or not.
    pub fn document_epoch(&self) -> u64 {
        self.geometry_epoch.max(self.record_epoch)
    }

    pub(super) fn new() -> Self {
        Self {
            camera_generation: 0,
            geometry_epoch: GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed),
            viewport_motion: None,
            shown_of: None,
            record_epoch: 0,
            projection_bounds_epoch: std::cell::Cell::new(0),
            block_epoch: GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed),
            render_id: GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed),
            render_lifetime: Arc::new(()),
            groups_epoch: 0,
            named_selections_epoch: 0,
            draw_depth_generation: std::cell::Cell::new(0),
            draw_depths_moved_epoch: std::cell::Cell::new(0),
            draw_depth_prints: std::cell::Cell::new([0; 2]),
            draw_depth_side_generations: std::cell::Cell::new([0; 2]),
            layout_epoch: 0,
            scale_epoch: 0,
            ucs_epoch: 0,
        }
    }
}

/// What the scene builds for each entity it draws beyond wires: the hatch
/// fills, the meshes of solids and surfaces (in model space and in blocks),
/// the solid B-reps, the raster images, and where materials are read from.
pub struct EntityModels {
    /// GPU render data for hatch fills, keyed by the DXF entity Handle.
    pub hatches: HashMap<Handle, HatchModel>,
    /// GPU render data for solid meshes (the kernel Shell/Solid tessellation).
    /// Top-level (layout-owned) solids only, stored in the offset-relative
    /// render frame and drawn flat.
    pub meshes: HashMap<Handle, MeshLodSet>,
    /// Directory of the opened drawing, used to resolve relative AcDbMaterial
    /// bitmap maps. `None` for unsaved drawings and browser uploads.
    pub material_base_dir: Option<std::path::PathBuf>,
    /// Meshes of block-definition solids, kept in *block-local* coordinates
    /// (no world_offset). They are not drawn directly; each INSERT of the
    /// owning block emits a transformed instance so a block placed at an
    /// INSERT scale renders at the right size. (#123)
    pub block_meshes: HashMap<Handle, MeshLodSet>,
    /// Kernel B-reps used by solid operations and exact-geometry saves.
    pub solid_models: HashMap<Handle, ocs_solid::model::Brep>,
    /// GPU render data for raster images (RasterImage entities), keyed by handle.
    pub images: HashMap<Handle, ImageModel>,
    /// Solids whose meshes the open left to a background job: a mesh rebuild
    /// skips them, and the job's meshes are installed with
    /// [`Scene::install_deferred_meshes`].
    pub pending_meshes: std::collections::HashSet<Handle>,
    pub early_block_mesh: Option<EarlyBlockMesh>,
}

impl EntityModels {
    pub(super) fn new() -> Self {
        Self {
            pending_meshes: Default::default(),
            early_block_mesh: None,
            hatches: HashMap::default(),
            meshes: HashMap::default(),
            material_base_dir: None,
            block_meshes: HashMap::default(),
            solid_models: HashMap::default(),
            images: HashMap::default(),
        }
    }
}

/// How the scene draws what it shows: the selection colour, effect and
/// widening, edge colour and occluded edges, transparency, the model
/// lineweight scale, the annotation scale and the local extent and centre.
pub struct DisplaySettings {
    /// Color used to draw the selection highlight overlay wires (SELECTIONEFFECTCOLOR).
    pub selection_color: [f32; 4],
    /// Whether selection visual effect (glow/highlight) is enabled (SELECTIONEFFECT).
    pub selection_effect: bool,
    /// Extra screen pixels the selection highlight is drawn wider.
    pub selection_widen: f32,
    /// Screen pixels the selection halo reaches beyond the object.
    pub selection_halo: f32,
    /// VSEDGECOLOR: edge colour of the shaded-with-edges modes (`None`: black).
    pub edge_color: Option<[u8; 3]>,
    /// VSOCCLUDEDEDGES: HiddenLine draws the edges behind faces dashed.
    pub occluded_edges: bool,
    /// Whether entity transparency is honoured on screen. When false the
    /// wire shader forces every line opaque (a uniform toggle, no retessellate).
    pub transparency_display: bool,
    /// User-adjustable model-space lineweight preview multiplier.
    pub model_lineweight_scale: f32,
    /// LINESMOOTHING: soft line edges; off draws them with sharp pixels (a
    /// uniform toggle, no retessellate).
    pub line_smoothing: bool,
    /// The Options override that shows lineweights in every drawing,
    /// whatever its own `$LWDISPLAY` says (#4932).
    pub lineweights_always: bool,
    /// Dense model-space cluster half-span used for viewport recovery.
    pub local_extent_max: f32,
    /// Dense model-space cluster median used for viewport recovery.
    pub local_center: [f64; 2],
    /// Current annotation scale (CANNOSCALE equivalent).
    /// Multiplier applied to Text/MText/Dimension sizes during tessellation.
    /// 1.0 = no scaling. 50.0 = "1:50" drawing scale.
    pub annotation_scale: f32,
    /// SELECTIONANNODISPLAY: 1 shows a selected annotative object's other
    /// scale representations dimmed, 0 hides them.
    pub selection_anno_display: i16,
    /// ANNOMONITOR: 1 marks dimensions whose association no longer resolves.
    pub anno_monitor: i16,
    /// VPAREAS: the Model view outlines the area of each layout viewport.
    pub viewport_areas: bool,
    /// PICKLOCKED: objects on a locked layer can be selected (they are never
    /// editable). Off takes them out of every selection; they stay visible
    /// and snappable.
    pub pick_locked: bool,
    /// The profile's fade ratios (`block_cache::Fades`).
    pub display_options: crate::scene::cache::block_cache::DisplayOptions,
    /// VSEDGESMOOTH: the crease angle in degrees the meshes draw their
    /// edges at (`entities::mesh::crease_edges`).
    pub edge_smooth: f32,
}

impl DisplaySettings {
    pub(super) fn new() -> Self {
        Self {
            selection_color: crate::scene::model::wire_model::WireModel::SELECTED,
            selection_widen: 0.0,
            selection_halo: 8.0,
            edge_color: None,
            occluded_edges: false,
            selection_effect: true,
            transparency_display: true,
            model_lineweight_scale: 1.0,
            line_smoothing: true,
            lineweights_always: false,
            local_extent_max: 1e9,
            local_center: [0.0, 0.0],
            annotation_scale: 1.0,
            selection_anno_display: 1,
            anno_monitor: -2,
            viewport_areas: false,
            pick_locked: true,
            display_options: cache::block_cache::profile_display_options(),
            edge_smooth: crate::entities::mesh::DEFAULT_EDGE_SMOOTH,
        }
    }
}

/// What the constraints an edit took out leave behind.
#[derive(Debug, Default)]
#[must_use]
pub struct ConstraintLeftovers {
    pub(super) dimensions: Vec<Handle>,
    pub(super) parameters: Vec<String>,
}

/// The drawing's parametric state as the session keeps it: the constraint
/// sets and what a solve moved, how constraints and dynamic dimensions are
/// shown and hidden, the named parameters and the native graph fingerprint.
pub struct Parametrics {
    /// Handles a constraint addition's solve moved that the command did not
    /// name. The result driver clears the list at the outermost result and
    /// drains it once that result is applied; a command that adds constraints
    /// without a result drains it itself.
    pub constraint_network_moves: Vec<Handle>,
    /// Scratch list a solve fills with the entities it moved, whether or not
    /// anyone asked for a report. Only a constraint addition copies it into
    /// `constraint_network_moves`; every other solve drops it.
    pub(super) solve_moved: Vec<Handle>,
    /// The edit being written trims its objects (FILLET, TRIM, BREAK): a
    /// constrained end it moves lets go instead of pulling the edit back.
    pub edit_cuts_ends: bool,
    /// CONSTRAINTNAMEFORMAT: what a dynamic dimension's text shows —
    /// 0 the parameter name, 1 the value, 2 `name=value`.
    pub constraint_name_format: u8,
    /// DYNCONSTRAINTDISPLAY: whether dynamic dimensions draw at all.
    pub dynamic_constraint_display: bool,
    /// Dynamic dimensions DCHIDE or DYNCONSTRAINTDISPLAY 0 keep off screen.
    pub(super) hidden_dynamic_dimensions: HashSet<Handle>,
    /// The camera generation the dynamic dimensions were last scaled for.
    pub(super) dynamic_dimension_camera_gen: Option<u64>,
    /// Session-only visibility overrides for constraint glyphs.
    pub(super) hidden_parametric_constraints: HashSet<(
        parametric_constraints::ParametricScope,
        parametric_constraints::ConstraintId,
    )>,
    /// Constraint glyphs explicitly shown through the constraint-bar commands.
    pub(super) shown_parametric_constraints: HashSet<(
        parametric_constraints::ParametricScope,
        parametric_constraints::ConstraintId,
    )>,
    /// Bumped on every parametric-constraint-set mutation (add / remove /
    /// metadata edit / visibility override / whole-set restore). The
    /// constraint-glyph memoization keys on this so a stale cache can never
    /// outlive the edit that invalidated it — a missed bump is a
    /// correctness bug (stale glyphs), not just a perf miss.
    pub(super) constraints_epoch: u64,
    /// Content hash of the constraint model as of the last
    /// `sync_native_parametric_graph`, letting geometry-only edits skip the
    /// graph rebuild. `None` until the first sync records one.
    pub(super) native_graph_fingerprint: Option<u64>,
}

impl Parametrics {
    pub(super) fn new() -> Self {
        Self {
            constraint_network_moves: Vec::new(),
            solve_moved: Vec::new(),
            edit_cuts_ends: false,
            constraint_name_format: 2,
            dynamic_constraint_display: true,
            hidden_dynamic_dimensions: HashSet::default(),
            dynamic_dimension_camera_gen: None,
            hidden_parametric_constraints: HashSet::default(),
            shown_parametric_constraints: HashSet::default(),
            constraints_epoch: 0,
            native_graph_fingerprint: None,
        }
    }
}

/// What the view highlights beyond the selection: the entity under the cursor
/// and what it expands to, the constraint and box hover highlights, the DUCS
/// face, the picked face, the count display and control-vertex nets.
pub struct Highlights {
    /// COUNT mode colours: counted references in COUNTCOLOR, overlapping
    /// duplicates in COUNTERRORCOLOR, everything else faded. `None` outside
    /// count mode.
    pub count_display: Option<CountDisplay>,
    /// Entity drawn with the selection-highlight colour without being part
    /// of the real selection — used to preview a row in the cycling list box.
    pub hover_highlight: Option<Handle>,
    /// The raw selectable-group expansion of `hover_highlight`, kept in sync
    /// by [`Scene::set_hover_highlight`]. Storing it lets
    /// [`Scene::hover_highlight_handles`] — called every rendered frame —
    /// reuse the expansion instead of re-running the group scan, and lets
    /// `set_hover_highlight` compare old vs new contribution without a second
    /// expansion pass.
    pub(super) hover_expanded: HashSet<Handle>,
    /// All entities related to the constraint indicator currently under the cursor.
    pub(super) constraint_hover_highlights: HashSet<Handle>,
    /// Entities a selection box still being drawn would catch on release
    /// (SELECTIONPREVIEW), expanded to their selectable groups.
    pub(super) box_hover_highlights: HashSet<Handle>,
    /// Sub-entity references related to that indicator. Polyline segments are
    /// drawn separately so hovering one constraint does not light the whole chain.
    pub(super) constraint_hover_refs: Vec<crate::scene::parametric_constraints::ParametricRef>,
    pub(super) constraint_hover_wires: Vec<WireModel>,
    /// The sources of the selected following lines, and their halo.
    pub(super) followed_sources: Vec<(document::types::Vector3, document::types::Vector3)>,
    pub(super) followed_source_wires: Vec<WireModel>,
    /// Dynamic UCS: the outline of the planar solid face a first point
    /// would align the UCS to, with the solid and face it outlines.
    pub(super) ducs_face: Option<(Handle, u32)>,
    pub(super) ducs_face_wires: Vec<WireModel>,
    /// The face or edge of a solid a Ctrl+click would pick, and its halo.
    pub(super) part_hover: Option<(Handle, u32)>,
    /// The state of the drawing `part_hover_wires` was made in.
    pub(super) part_hover_epoch: u64,
    pub(super) part_hover_wires: Vec<WireModel>,
    /// SOLIDEDIT: the outlines of the faces picked so far, and the key of
    /// the picks they were built from.
    pub(super) picked_face_key: u64,
    pub picked_face_wires: Vec<WireModel>,
    /// Control nets shown by CVSHOW, by surface.
    pub(super) cv_net_wires: HashMap<Handle, Vec<WireModel>>,
    /// Incremented when only the *hover / box-preview / constraint / filter*
    /// highlight set changes, with no change to the committed selection.
    /// The xray overlay splits its caches on the two generations: a rollover
    /// or marquee tick rebuilds only the hover half, never the committed
    /// selection's GPU buffers (which are sized by the whole selection).
    pub hover_generation: u64,
}

impl Highlights {
    pub(super) fn new() -> Self {
        Self {
            count_display: None,
            hover_highlight: None,
            hover_expanded: HashSet::default(),
            constraint_hover_highlights: HashSet::default(),
            box_hover_highlights: HashSet::default(),
            constraint_hover_refs: Vec::new(),
            constraint_hover_wires: Vec::new(),
            followed_sources: Vec::new(),
            followed_source_wires: Vec::new(),
            ducs_face: None,
            ducs_face_wires: Vec::new(),
            part_hover: None,
            part_hover_epoch: 0,
            part_hover_wires: Vec::new(),
            picked_face_key: 0,
            picked_face_wires: Vec::new(),
            cv_net_wires: HashMap::default(),
            hover_generation: 0,
        }
    }
}

/// How the drawing is looked at: the camera and the previous view, the model
/// space tiles and panes, the view cube, the last frame's aspect and scale,
/// navigation timing and the background colours.
pub struct ViewState {
    pub camera: Rc<RefCell<Camera>>,
    /// The views before and after this one, for ZOOM Previous and ZOOM Next.
    /// Not part of the drawing history.
    pub(super) history: view_history::ViewHistory,
    /// Model-space tiled viewport layout. One full-window tile by default;
    /// the split buttons / VPORTS subdivide the active tile.
    pub model_tiles: RefCell<Vec<ModelTile>>,
    /// Index of the active model tile (camera input + overlays target it).
    pub active_model_tile: std::cell::Cell<usize>,
    /// pane_grid layout tree for the Model tab — the source of truth for the
    /// tile split layout, resize and focus. `model_tiles` (the renderer's
    /// per-pane data: camera / render-mode / grid) is kept in lock-step with
    /// it, and its rects are derived from the pane regions. Each pane's value
    /// is the index of its backing `ModelTile`. Paper layout is unaffected.
    /// Plain field (not a `RefCell`) so the view can borrow it for the
    /// `PaneGrid` widget's lifetime; mutated through `&mut Scene` in update.
    pub model_panes: iced::widget::pane_grid::State<usize>,
    /// The drawing's own views while a window shows its views instead.
    pub(super) aside: Option<views_aside::ViewsAside>,
    /// Natural width of the Model viewport control bar. `DensitySwap` updates
    /// it during layout; every pane-grid geometry calculation reads it on the
    /// next frame so a pane cannot become narrower than its controls.
    pub(super) model_pane_min_px: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// UCS→world rotation for the ViewCube, kept in sync with the tab's active
    /// UCS by `DocumentTab::sync_ucs_to_scene`. Identity = WCS. Applied only in
    /// model space so the cube's faces follow the user's coordinate system.
    pub viewcube_ucs: glam::Mat4,
    /// Custom model-space background fill color for Wipeout entities.
    /// Set from the active tab's `bg_color`; defaults to dark grey.
    pub bg_color: [f32; 4],
    /// Custom paper-space background fill color for Wipeout entities.
    pub paper_bg_color: [f32; 4],
    /// The desk around a layout's sheet (Options › Display).
    pub desk_bg_color: [f32; 4],
    /// Last viewport aspect ratio captured by the render pipeline. Used by
    /// `view_world_aabb` to compute the world-space view rect on demand.
    pub(super) last_render_aspect: std::cell::Cell<f32>,
    /// World units that map to one screen pixel at the current camera +
    /// viewport size, captured each render. Drives the LOD pixel-size cull
    /// in expand_insert / tessellate_entity. 0 means "not yet set" — culling
    /// falls back to None.
    pub(super) last_world_per_pixel: std::cell::Cell<f32>,
    /// Display scale factor (`viewport.scale_factor()`, stored as `f32` bits)
    /// captured by the GPU renderer so rasterized OLE/underlay textures match
    /// physical framebuffer pixels on HiDPI/Retina displays.
    pub(super) last_display_scale: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Width over height of the view last drawn.
    pub(super) last_view_aspect: std::cell::Cell<f32>,
    /// ViewCube hover region (0..25, face/edge/corner index), driven by the
    /// `CursorMoved` message that the cube hit-area overlay publishes. Lives
    /// here so the unified render path can read it for the active viewport
    /// without depending on the shader widget's internal `Program::State`
    /// (which can miss events under overlapping overlays).
    pub viewcube_hover: std::cell::Cell<Option<usize>>,
    /// The cube's opacity this frame: 1 while the cursor is over the
    /// navigation corner, else NAVVCUBEOPACITY.
    pub viewcube_opacity: std::cell::Cell<f32>,
    /// NAVVCUBEORIENT 0: the cube keeps to the world whatever the UCS is.
    pub viewcube_on_world: std::cell::Cell<bool>,
    /// Interaction-LOD state: `camera_generation` seen on the previous frame and
    /// the wall time it last changed. Used to detect "the view is actively being
    /// panned / zoomed / orbited" so the expensive per-pixel hatch pass can be
    /// suppressed while moving and rendered once on settle (held by the
    /// scene-render cache). See [`Scene::navigating_lod`].
    pub(super) nav_last_gen: std::cell::Cell<u64>,
    pub(super) nav_changed_at: std::cell::Cell<Option<iced::time::Instant>>,
    pub(super) plan_preview_at: std::cell::Cell<Option<iced::time::Instant>>,
    /// A picture is being built, off the screen. It has no later frame to catch
    /// up on a move that just ended, so it is of a view at rest.
    pub(super) picture: std::cell::Cell<bool>,
    /// The geometry epoch last seen and when it changed: see
    /// [`Scene::geometry_settling`].
    pub(super) geometry_seen: std::cell::Cell<(u64, Option<iced::time::Instant>)>,
    /// Latest pan / zoom / rotate event waiting for the renderer. Present only
    /// while PERF tracing is enabled; consumed by the active shader primitive.
    pub(super) nav_perf_pending: std::cell::Cell<Option<NavPerfSample>>,
    /// When the memory of the view was last written to the perf log.
    pub(super) view_memory_recorded: std::cell::Cell<Option<iced::time::Instant>>,
    /// A floating pallet over the model view (x, y, width, height in the
    /// view's own pixels): zooms that frame something frame it in the part
    /// of the view it leaves free.
    pub fit_cover: std::cell::Cell<Option<[f32; 4]>>,
}

impl ViewState {
    pub(super) fn new() -> Self {
        Self {
            camera: Rc::new(RefCell::new(Camera::default())),
            history: Default::default(),
            model_tiles: RefCell::new(vec![ModelTile {
                rect: iced::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
                camera: Camera::default(),
                render_mode: document::entities::ViewportRenderMode::Wireframe2D,
                grid_on: false,
                snap_on: false,
                spacing: ViewSpacing::default(),
                plan_lock: PlanLock::default(),
                hidden_clouds: Default::default(),
                cloud_look: Default::default(),
                geo_map: live_map::GeoMapMode::OFF,
            }]),
            active_model_tile: std::cell::Cell::new(0),
            // One pane mapped to tile 0 — matches the single default tile above.
            model_panes: iced::widget::pane_grid::State::new(0).0,
            aside: None,
            model_pane_min_px: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            viewcube_ucs: glam::Mat4::IDENTITY,
            bg_color: [33.0 / 255.0, 40.0 / 255.0, 48.0 / 255.0, 1.0],
            paper_bg_color: [1.0, 1.0, 1.0, 1.0],
            desk_bg_color: PAPER_DESK_COLOR,
            last_render_aspect: std::cell::Cell::new(16.0 / 9.0),
            last_world_per_pixel: std::cell::Cell::new(0.0),
            last_display_scale: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(
                0.0_f32.to_bits(),
            )),
            last_view_aspect: std::cell::Cell::new(0.0),
            viewcube_hover: std::cell::Cell::new(None),
            // NAVVCUBEOPACITY default until the first cursor move.
            viewcube_opacity: std::cell::Cell::new(0.5),
            viewcube_on_world: std::cell::Cell::new(false),
            nav_last_gen: std::cell::Cell::new(0),
            nav_changed_at: std::cell::Cell::new(None),
            plan_preview_at: std::cell::Cell::new(None),
            picture: std::cell::Cell::new(false),
            geometry_seen: std::cell::Cell::new((0, None)),
            nav_perf_pending: std::cell::Cell::new(None),
            view_memory_recorded: std::cell::Cell::new(None),
            fit_cover: std::cell::Cell::new(None),
        }
    }
}

/// What commands and tools show before they change the drawing: the
/// preview wires, hatches and text, the interim wire, and the entities a
/// preview hides.
pub struct Previews {
    /// Entity handles temporarily removed from the base render while an
    /// interactive grip preview draws their live replacement.
    /// Separate from object isolation so a grip can never activate the
    /// isolation status or be captured in its undo state.
    pub preview_hidden: HashSet<Handle>,
    /// Source handles replaced by an active command preview. Kept separate
    /// from grip state so either interaction can clean up only its own hides.
    pub(super) command_preview_hidden: HashSet<Handle>,
    /// Objects a selection filter would find, shown before it is applied.
    pub(super) filter_preview_highlights: HashSet<Handle>,
    /// Objects the running command points out, e.g. the members of the
    /// group GROUPEDIT is editing.
    pub(super) command_highlights: HashSet<Handle>,
    /// In-progress preview wires while a command is active (rubber-band + object ghosts).
    pub preview_wires: Vec<WireModel>,
    /// Candidate wireframes produced by editable solid-history grips. The
    /// resident body remains untouched until the grip is committed.
    pub(super) solid_history_preview_wires: HashMap<Handle, Vec<WireModel>>,
    /// Live hatch fill used by interactive edits such as dragging the pattern
    /// origin grip. Kept separate from the resident hatch set so moving one
    /// pattern never re-uploads every hatch in a large drawing.
    pub preview_hatches: Arc<Vec<HatchModel>>,
    /// In-progress preview SDF glyph quads (grip drag / command preview). Rides
    /// a per-frame GPU buffer separate from the epoch-cached base text so the
    /// dragged text stays visible while it's hidden from the base set (#316).
    pub preview_text: Vec<crate::scene::pipeline::text_gpu::TextVertex>,
    /// Committed-segment wire drawn during multi-point commands (normal colour).
    pub interim_wire: Option<WireModel>,
    /// Temporary graphics a tool leaves on the drawing (the Traverse
    /// Editor's labels): drawn until REGEN or the tool clears them, never
    /// part of the drawing.
    pub temp_graphics: Vec<WireModel>,
    /// Earlier temporary graphics a tool left behind (not erased when it
    /// moved on); REGEN clears them.
    pub kept_temp_graphics: Vec<WireModel>,
    /// A plugin's staged provisional overlays (API v52, stage S09): drawn
    /// until the staging plugin discards them or the host tears them down,
    /// never part of the drawing and never cleared by REGEN or by a tool's
    /// own temporary graphics.
    pub plugin_overlays: Vec<WireModel>,
}

impl Previews {
    pub(super) fn new() -> Self {
        Self {
            preview_hidden: HashSet::default(),
            command_preview_hidden: HashSet::default(),
            filter_preview_highlights: HashSet::default(),
            command_highlights: HashSet::default(),
            preview_wires: vec![],
            solid_history_preview_wires: HashMap::default(),
            preview_hatches: Arc::new(Vec::new()),
            preview_text: vec![],
            interim_wire: None,
            temp_graphics: vec![],
            kept_temp_graphics: vec![],
            plugin_overlays: vec![],
        }
    }
}

/// Keep the allocations behind the two pointer keys reserved without
/// extending the lifetime of the input vectors or their geometry.
pub(super) struct StyledHatches {
    pub(super) _source: std::sync::Weak<Vec<HatchModel>>,
    pub(super) _fills: Option<std::sync::Weak<Vec<HatchModel>>>,
    pub(super) models: Arc<Vec<HatchModel>>,
}

/// What the renderer and the pickers derive from the drawing and keep
/// between frames: tessellated wires, hatches, images and meshes per space,
/// the paper-space renders, the interaction indexes and the name lists.
/// None of it is saved; every entry is keyed by the epochs it was built for.
pub struct RenderCaches {
    pub(super) selection_types: RefCell<selection::SelectionTypes>,
    pub(super) similar_matches: RefCell<Option<selection::SimilarMatches>>,
    /// Extra scale representations for highlighted annotative entities. These
    /// stay outside the resident wire set so rollover and selection never
    /// invalidate normal geometry, picking, or snapping caches.
    pub(super) annotation_highlight_cache: RefCell<HashMap<u64, Arc<Vec<WireModel>>>>,
    // The selected part is independent of box/rollover hover changes.
    pub(super) annotation_selected_cache: RefCell<HashMap<u64, AnnotationSelectedEntry>>,
    /// File-open-prepared index for non-graphical semantic object lookups.
    pub object_data_cache: crate::entities::object_data::ObjectDataCache,
    /// Native AcDbLight/Sun inputs, separated by rendered block and viewport
    /// frozen-layer signature. Invalidated only when a light entity changes;
    /// ordinary geometry edits never rescan the drawing's lights.
    pub(super) lighting_cache: RefCell<HashMap<(Handle, u64), Vec<SceneLight>>>,
    pub(super) constraint_status_cache: RefCell<parametric_solve::status::Cache>,
    /// Cached scoped document and last evaluated parameter preview for the
    /// active dynamic block grip drag.
    pub(super) dynamic_preview_cache: Option<preview::block_parameter::DynamicPreviewCache>,
    /// Cached fingerprint of `selected`, recomputed lazily after mutations.
    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub(super) selection_fingerprint_cache: u64,
    /// Shared wire + segment broad phase for snapping, hover, click/cycling and
    /// area selection. The source pointer is part of the key because a camera
    /// cull can replace the wire Arc without changing `geometry_epoch`.
    pub(super) interaction_index_cache: RefCell<Vec<InteractionIndexEntry>>,
    /// Large resident interaction index kept as an immutable base across small
    /// entity edits. Geometry-journal handles form a tombstone/delta overlay;
    /// the exact index is rebuilt only after the overlay grows too large.
    pub(super) interaction_base_index_cache: RefCell<
        Option<(
            u64,
            u64,
            Arc<crate::scene::pick::interaction_index::InteractionIndex>,
        )>,
    >,
    /// Index of only the live handles changed since the immutable interaction
    /// base. Reused across pointer events so a large unchanged block is never
    /// re-indexed merely because one top-level entity was added or removed.
    pub(super) interaction_overlay_index_cache: RefCell<Option<Arc<InteractionOverlayIndex>>>,
    /// Auxiliary broad phase for hatch-only objects, by interaction space
    /// (`interaction_fill_space_key`), newest last: an entered viewport keeps
    /// its own beside the model's.
    pub(super) interaction_handle_index_cache: RefCell<
        Vec<(u64, u64, Arc<crate::scene::pick::interaction_index::InteractionHandleIndex>)>,
    >,
    /// Index built from every SortEntitiesTable in the document.
    /// Maps block_handle → (entity_handle.value() → sort_handle.value()).
    /// Replaces the O(objects) linear scan inside `wires_for_block()` with an O(1) lookup.
    pub(super) sort_cache: RefCell<Option<(u64, SortOrders)>>,
    /// Per-entity stable draw-order depth keyed by entity handle. Initial order
    /// is assigned sparse integer labels; Add/Delete never renormalizes existing
    /// siblings, so a structural edit updates only the changed entity's GPU
    /// constants. `[depth, half]` retains a fixed child sub-range for block
    /// composition. Full sort/layout/block changes rebuild the labels.
    pub(super) draw_depth_cache: RefCell<Option<DrawDepthCache>>,
    /// [`Scene::block_solid_snaps`] for one geometry epoch.
    pub(super) block_solid_snaps_cache: RefCell<Option<(u64, Arc<BlockSolidSnaps>)>>,
    /// Cached hatch fill models, keyed by target block and geometry_epoch. View culling
    /// is handled at draw time via `hatch_skip_flags` in the pipeline,
    /// not at build time — that lets the GPU buffer stay stable across
    /// pan/zoom while still skipping out-of-view hatches.
    /// Keyed by geometry and selection in paper space. Model-space selection
    /// tint is drawn through the small live overlay so selecting one hatch
    /// does not rebuild and re-upload every resident hatch.
    pub(super) hatch_cache: RefCell<HashMap<FillKey, AtEpochFor<Vec<HatchModel>>>>,
    /// The selected fills for the halo mask, keyed independently from the
    /// resident hatch set.
    pub(super) selected_hatch_overlay_cache: RefCell<Option<AtEpochFor<Vec<HatchModel>>>>,
    /// `(selection_generation, geometry_epoch, selected count, fill count)` →
    /// (selected fill signature, any table selected). Every view build asks;
    /// a select-all would walk the whole selection each frame.
    pub(super) selection_summary: std::cell::Cell<Option<SelectionSummary>>,
    /// Cached wipeout fill models, keyed by target block and geometry_epoch. Same
    /// reasoning as `hatch_cache`.
    /// The last part is [`Scene::paper_mask_sig`].
    pub(super) wipeout_cache: RefCell<HashMap<MaskKey, AtEpoch<Vec<HatchModel>>>>,
    /// Cached image models, keyed by target block, layer walk and
    /// geometry_epoch. No camera key needed here.
    pub(super) image_cache: RefCell<HashMap<FrozenImageKey, AtEpoch<Vec<ImageModel>>>>,
    /// The root entities of a block an image or fill walk visits
    /// (`content_walk_targets`), with the geometry epoch and entity count they
    /// were found at.
    pub(super) content_walk_targets: RefCell<HashMap<Handle, (u64, usize, WalkTargets)>>,
    /// Cached mesh models, keyed by target block and geometry_epoch.
    pub(super) mesh_cache: RefCell<HashMap<FillKey, AtEpoch<MeshList>>>,
    /// Picking mesh source for a non-model active space, keyed by geometry epoch
    /// and interaction block. Model/MSPACE reuse `mesh_cache` directly.
    pub(super) interaction_mesh_cache: RefCell<Option<(u64, u64, Arc<MeshList>)>>,
    /// The bodies of architectural objects, and the mesh lists with them.
    pub(super) arch_bodies: RefCell<arch_bodies::ArchBodies>,
    /// Direct handle → expanded mesh-set indices for the current renderer mesh
    /// source. Block instances may contribute several sets under one Insert
    /// handle. The weak source guard prevents stale pointer reuse.
    #[allow(clippy::type_complexity)]
    pub(super) mesh_pick_lookup_cache: RefCell<
        Option<(
            usize,
            std::sync::Weak<MeshList>,
            Arc<HashMap<Handle, Vec<u32>>>,
        )>,
    >,
    /// The box around the vertices of each mesh the current renderer mesh
    /// source draws, by the mesh's address: the references of a block share
    /// one. The box and lasso tests tell the solids clear of a selection from
    /// it. Guarded by the weak source like the lookup above.
    #[allow(clippy::type_complexity)]
    pub(super) mesh_pick_boxes_cache: RefCell<
        Option<(
            usize,
            std::sync::Weak<MeshList>,
            Arc<rustc_hash::FxHashMap<usize, [glam::DVec3; 2]>>,
        )>,
    >,
    /// Per-viewport (VP-frozen-layer) filtered fill / image / mesh sets, keyed by
    /// the order-independent signature of the viewport's frozen-layer set. A
    /// content viewport that freezes layers must hide their hatches, 2-D solids,
    /// images/OLE and 3-D solids too — not just wires — so these hold the
    /// filtered variants. Viewports sharing a frozen set share one entry (like
    /// the resident wire set). Empty for a viewport with no frozen layers (it
    /// reuses the unfiltered `*_arc` sets directly).
    pub(super) frozen_hatch_cache: RefCell<HashMap<FrozenFillKey, AtEpochFor<Vec<HatchModel>>>>,
    pub(super) frozen_wipeout_cache: RefCell<HashMap<FrozenFillKey, AtEpoch<Vec<HatchModel>>>>,
    pub(super) frozen_image_cache: RefCell<HashMap<FrozenImageKey, AtEpoch<Vec<ImageModel>>>>,
    /// The wires of the views that hide point clouds, by view.
    pub(super) hidden_cloud_wires: RefCell<HashMap<usize, hidden_clouds::HiddenCloudWires>>,
    /// Point clouds shown by the model content, keyed by target block,
    /// frozen-layer signature, view, the clouds the view hides and its look, per
    /// geometry epoch, points that came for close views and view focus.
    pub(super) point_cloud_cache: RefCell<HashMap<PointCloudKey, PointCloudEntry>>,
    pub(super) frozen_mesh_cache: RefCell<HashMap<FrozenFillKey, AtEpoch<MeshList>>>,
    /// Viewports that carry layer color/alpha/linetype/lineweight overrides.
    /// Cached per geometry epoch so ordinary viewports can share render data.
    pub(super) viewport_style_override_cache: RefCell<Option<(u64, HashSet<Handle>)>>,
    /// Model-space INSERTs that carry a view-representation binding, as
    /// `(insert, bound viewport)` pairs, cached for the geometry epoch and
    /// model-space block they were collected for. Every content viewport asks
    /// which references hide inside it on every frame; without this the answer
    /// came from a full document scan per viewport.
    pub(super) view_rep_reference_cache: RefCell<Option<ViewRepReferences>>,
    /// Handles of the drawing's `Scale` objects, keyed by
    /// `(geometry_epoch, scale_epoch, objects.len())`. Paper viewports ask for
    /// their annotation scale several times per frame; a drawing carrying
    /// hundreds of thousands of non-scale objects (GIS object data) paid a
    /// full object-table scan for each ask.
    pub(super) scale_handle_cache: RefCell<Option<ScaleHandles>>,
    /// `document.extension_dictionary_handle(owner)` answers, for the
    /// `(geometry_epoch, objects.len())` they were found at. An owner with no
    /// extension dictionary (most viewports and layouts) sends that lookup
    /// over every object; paper views asked it several times per frame.
    pub(super) ext_dict_cache: RefCell<ExtensionDictionaries>,
    /// Cached block-instance hatches for hit-testing, keyed by geometry_epoch.
    /// The set is geometry-derived, so a camera move or hover never invalidates
    /// the shared graph result.
    /// Block references' fills by interaction space, newest last (as above).
    pub(super) insert_hatch_cache: RefCell<Vec<AtEpochFor<HatchesByInsert>>>,
    // Independent of the active view. A negative result records the size
    // limit so that another viewport does not retry the same allocation.
    pub(super) hatch_sources: RefCell<Option<(u64, Option<Arc<render_graph::HatchSources>>)>>,
    /// Sheet "dressing" cache over the unified resident set: the paper sheet
    /// drops its own border wire and appends the printable-area guide.
    /// Per-layout `(geometry_epoch, content gen, wires)` — the base is
    /// camera-independent, so paper pan/zoom and Model↔Paper tab switches keep
    /// every already-visited sheet warm.
    pub(super) paper_sheet_cache: RefCell<HashMap<String, (u64, u64, WireSet)>>,
    /// Layout viewport handles, collected from the owning block record once per
    /// geometry epoch. Avoids walking every document entity on every Paper
    /// pan/zoom frame just to rediscover the same handful of viewports.
    pub(super) paper_viewport_cache: RefCell<HashMap<String, PaperViewportCache>>,
    /// Stable Paper sheet fill/image sources. Without this cache every camera
    /// movement scanned the whole document for wipeouts and recreated the same
    /// Arcs, making Paper frame construction CPU-bound on large drawings.
    pub(super) paper_sheet_render_cache: RefCell<HashMap<String, PaperSheetRenderCache>>,
    /// The sheet's models split at the first content viewport's draw order.
    pub(super) paper_sheet_split_cache: RefCell<paper::SheetSplitCache>,
    pub(super) styled_wire_cache: RefCell<HashMap<StyledWireKey, AtEpoch<Vec<WireModel>>>>,
    pub(super) styled_hatch_cache: RefCell<HashMap<StyledHatchKey, StyledHatches>>,
    pub(super) styled_wire_fill_cache: RefCell<HashMap<StyledFillKey, Arc<Vec<HatchModel>>>>,
    /// Per-viewport projected wire cache for paper-space content viewports.
    /// Stores projected + clipped wires in paper-space coordinates.
    /// Maps vp_handle → (geometry_epoch, Vec<WireModel>).
    pub(super) paper_projected_cache: RefCell<HashMap<Handle, (u64, Vec<WireModel>)>>,
    /// Cached model-space bounding box, keyed by geometry_epoch.
    /// Avoids re-tessellating all entities on every ZOOM E / auto-fit call.
    pub(super) model_extents_cache: RefCell<Option<(u64, Option<WorldBox>)>>,
    /// Objects edited since the dependency index was built
    /// ([`Scene::note_dependency_changes`]).
    pub(super) dependency_dirty: RefCell<HashSet<Handle>>,
    /// Per-entity bounds of the model's resident wires, patched from the
    /// geometry journal so an edit refolds only the entities it touched.
    pub(super) model_wire_extents: RefCell<Option<camera_ops::WireExtents>>,
    /// Bounds of model space's meshes, rasters and fills, and the geometry
    /// epoch they were last confirmed at ([`Scene::kept_model_nonwire_bounds`]).
    pub(super) model_nonwire_bounds: RefCell<Option<(u64, Option<WorldBox>)>>,
    /// Memoised [`Scene::model_space_block_handle`] answer, keyed by the
    /// structural state it is derived from: the geometry epoch (a coarse
    /// structural change can replace the whole document), the layout epoch
    /// (Layout objects inserted/removed/renamed/reordered) and the object
    /// count (a direct `document.objects` insert/remove). The scene asks for
    /// the handle from 18 call sites, several per frame, and the DWG lookup
    /// walks every object until it finds the "Model" layout.
    pub(super) model_space_block_cache: std::cell::Cell<Option<(u64, u64, usize, Handle)>>,
    /// Reverse map: entity_handle → block_record_handle, built from entity_handles lists.
    /// Keyed by geometry_epoch. Eliminates the O(B) fallback scan in belongs_to_visible_block.
    pub(super) entity_block_map_cache: RefCell<Option<(u64, HashMap<Handle, Handle>)>>,
    /// Candidate handles per block, in document order and keyed by geometry epoch.
    pub(super) block_members_cache: RefCell<Option<BlockMembers>>,
    pub(super) leaders_by_annotation_cache: RefCell<(Option<u64>, HandlesByHandle)>,
    /// Insert/Viewport/Block/BlockEnd handles omitted by the spatial index.
    pub(super) unindexable_cache: RefCell<Option<(u64, Vec<Handle>)>>,
    /// The object types of the current layout, kept by entity so every
    /// edit (not only an add) updates them from the change journal.
    pub(super) layout_type_names_cache: RefCell<Option<selection::LayoutTypeNames>>,
    pub(super) layout_names_cache: RefCell<Option<(u64, std::sync::Arc<Vec<String>>)>>,
    /// VPAREAS: the area of each layout viewport, by geometry and layout epoch.
    pub(super) viewport_areas_cache: RefCell<Option<viewport_areas::AreasCache>>,
    /// VPAREAS: the areas as overlay wires, with the same key.
    pub(super) viewport_area_wires_cache: RefCell<Option<viewport_areas::AreaWiresCache>>,
    pub(super) scale_picker_cache: RefCell<Option<ScalePickerList>>,
    pub(super) ucs_names_cache: RefCell<Option<(u64, std::sync::Arc<[String]>)>>,
    /// Reverse dependencies from layer/style/block definitions to the top-level
    /// entities whose resident wire runs actually change. Kept independent from
    /// `geometry_epoch`: a layer colour toggle can reuse the index, invalidate
    /// only its dependants, and avoid a whole-document scan on every toggle.
    pub(super) dependency_index_cache: RefCell<Option<Arc<SceneDependencyIndex>>>,
    /// Boundary source → associative hatch handles. Source edits reuse this
    /// index instead of scanning the document during every drag step.
    pub(super) associative_hatch_source_cache: RefCell<Option<HashMap<Handle, Vec<Handle>>>>,
    /// Centre-mark source → carrier lines. See
    /// [`Self::associative_centerline_source_cache`].
    pub(super) associative_centermark_source_cache: RefCell<Option<HashMap<Handle, Vec<Handle>>>>,
    /// Whether the current space holds objects the drawing saves as invisible,
    /// keyed by `(geometry_epoch, space block)`. Read every frame by the
    /// isolation menus, so the entity scan runs once per edit, not per frame.
    pub(super) persisted_hidden_cache: std::cell::Cell<Option<(u64, Handle, bool)>>,
    /// Cached resolved document render environment (fog and background image), keyed by (geometry_epoch, document.objects.len()).
    pub(super) document_render_env_cache: RefCell<
        Option<(
            u64,
            usize,
            crate::scene::view::render::CachedDocumentRenderEnvironment,
        )>,
    >,
    /// Memoised constraint-glyph placements for the latest [`GlyphKey`](parametric_constraints::GlyphKey)
    /// (Task 3; overlay/hit consumers adopt it in Task 4). Single-slot memo:
    /// within one frame view + hit-test + dwell + click share the key (hits),
    /// camera motion misses once per frame by design, and edits just miss on
    /// the stale entry — no leak possible. `RefCell` + `Arc` shape mirrors
    /// `layout_names_cache`; a missed constraint bump serves stale glyphs, so
    /// every set mutation must bump `constraints_epoch`.
    pub(super) glyph_cache: RefCell<
        Option<(
            parametric_constraints::GlyphKey,
            Arc<[parametric_constraints::GlyphEntry]>,
        )>,
    >,
    /// Tessellated block definitions in block-local coords, keyed by render
    /// background and block epoch. Model and Paper adapt black/white colours
    /// differently; retaining both variants prevents a full block rebuild on
    /// every layout-tab switch.
    pub(super) block_defn_cache: RefCell<HashMap<u64, (u64, Arc<cache::block_cache::BlockCache>)>>,
    pub(super) model_layer_restore: RefCell<Option<layer_restore::ModelLayerRestore>>,
    /// Spatial index + always-emit list for top-level entities
    /// (Phase 2.1). Lazily rebuilt by `entity_index()` on
    /// `geometry_epoch` change. See `EntityIndex` for what each side
    /// holds and why both are needed.
    pub(super) entity_index_cache: RefCell<Option<(u64, EntityIndex)>>,
    /// Memoized Face3D split and source face slots of a resident wire set, keyed by its
    /// [`WIRE_CONTENT_GEN`] id. `split_face3d_wires` is an O(N) per-wire
    /// handle lookup + clone that otherwise re-runs every frame. A map, not a
    /// slot: a paper frame walks several sources (sheet + viewports).
    ///
    /// `None` for the second element means "no Face3D wire in this set — use
    /// the base set itself". The base `Arc` is deliberately NOT stored here:
    /// `try_resident_patch` can only move a resident set out for an
    /// incremental patch while its `Arc` is uniquely held, so pinning it in
    /// this cache would silently force a full rebuild on every edit (#358).
    #[allow(clippy::type_complexity)]
    pub(super) split_cache: RefCell<HashMap<u64, FaceWireSplit>>,
    /// The shared base without its walked complex linetypes, which each view
    /// draws at its own scale: `(base content, faces split off, the cut set)`,
    /// the set `None` when the base walks none.
    pub(super) base_walk_cut: RefCell<Option<WalkCut>>,
    /// Only weak references so an idle viewport cannot keep a raster alive.
    pub(super) plan_images: RefCell<HashMap<u64, view::render::PlanImages>>,
    /// Each view's overlay over the shared base (`ViewArenaBase`), by
    /// source and, for large plans, viewport. A small pan reuses the upload.
    pub(in crate::scene) overlay_cache:
        RefCell<HashMap<(u64, Option<u64>), view::render::CachedOverlay>>,
    /// The active model's REFEDIT partition, shared by its plan tiles.
    pub(super) refedit_base: RefCell<Option<view::render::RefeditBase>>,
    pub(super) refedit_placements: cache::block_cache::refedit::Placements,
    /// [`Scene::frozen_view_hidden`], by frozen-set signature and the
    /// dependency index it was read from.
    #[allow(clippy::type_complexity)]
    pub(super) frozen_view_hidden: RefCell<
        HashMap<
            u64,
            (
                std::sync::Weak<SceneDependencyIndex>,
                Arc<rustc_hash::FxHashSet<Handle>>,
                Arc<rustc_hash::FxHashSet<Handle>>,
            ),
        >,
    >,
    /// One unrestricted block-stub expansion, kept so repeated whole-set
    /// snap/pick queries over the same wires do not redo it. Keyed by the
    /// source wire set's identity and `geometry_epoch`.
    ///
    /// Measured need: on a paper-space viewport the resident-identity gate in
    /// `interaction_candidates_near_impl` fails, so every pointer move took
    /// the unindexed path and re-expanded the same 47 353 wires into the same
    /// 202 830 at ~75 ms. 355 such moves in one recorded session.
    ///
    /// The source is held weakly, not by address: a dropped `Arc` can be
    /// replaced at the same address within one epoch, and a bare pointer
    /// compare would then hand back another set's expansion.
    pub(super) stub_expansion_cache: RefCell<Option<StubExpansion>>,
    /// The latest filtered wire set per viewport. Keep the source weak so
    /// geometry changes can still patch a resident set in place.
    pub(super) viewport_frozen_member_cache: RefCell<HashMap<Handle, ViewportFrozenWires>>,
    /// Contents, each with the signature of frozen layers that hide nothing of it.
    pub(super) frozen_hides_nothing: RefCell<std::collections::VecDeque<(u64, u64)>>,
    /// How often a whole set was searched for what a viewport hides.
    #[cfg(test)]
    pub(super) frozen_member_scans: std::cell::Cell<usize>,
    /// Tables taken from others for display ([`Scene::derived_points`]).
    pub(super) derived_points: RefCell<Vec<DerivedPoints>>,
}

#[derive(Clone)]
pub(super) struct ViewportFrozenWires {
    pub(super) signature: u64,
    pub(super) source: std::sync::Weak<Vec<WireModel>>,
    pub(super) shown: Option<Arc<Vec<WireModel>>>,
    /// Content id of the source set `shown` was taken from: the base an
    /// edit's patch must start at for `shown` to be patched instead of copied.
    pub(super) source_gen: u64,
    /// Each object's run in `shown`, and where the trailing synthesized
    /// markers start; `None` until measured.
    pub(super) layout: Option<FrozenWiresLayout>,
}

#[derive(Clone, Default)]
pub(super) struct FrozenWiresLayout {
    pub(super) ranges: slot_table::RunRanges,
    pub(super) marker_start: usize,
    pub(super) blanks: usize,
}

impl RenderCaches {
    pub(super) fn new() -> Self {
        Self {
            selection_types: RefCell::default(),
            similar_matches: RefCell::new(None),
            annotation_highlight_cache: RefCell::new(HashMap::default()),
            annotation_selected_cache: RefCell::new(HashMap::default()),
            object_data_cache: crate::entities::object_data::ObjectDataCache::default(),
            lighting_cache: RefCell::new(HashMap::default()),
            dynamic_preview_cache: None,
            #[cfg(any(test, not(target_arch = "wasm32")))]
            selection_fingerprint_cache: 0,
            interaction_index_cache: RefCell::new(Vec::new()),
            interaction_base_index_cache: RefCell::new(None),
            interaction_overlay_index_cache: RefCell::new(None),
            interaction_handle_index_cache: RefCell::new(Vec::new()),
            sort_cache: RefCell::new(None),
            draw_depth_cache: RefCell::new(None),
            block_solid_snaps_cache: RefCell::new(None),
            hatch_cache: RefCell::new(HashMap::default()),
            selected_hatch_overlay_cache: RefCell::new(None),
            selection_summary: std::cell::Cell::new(None),
            wipeout_cache: RefCell::new(HashMap::default()),
            image_cache: RefCell::new(HashMap::default()),
            content_walk_targets: RefCell::new(HashMap::default()),
            mesh_cache: RefCell::new(HashMap::default()),
            interaction_mesh_cache: RefCell::new(None),
            arch_bodies: RefCell::default(),
            mesh_pick_lookup_cache: RefCell::new(None),
            mesh_pick_boxes_cache: RefCell::new(None),
            frozen_hatch_cache: RefCell::new(HashMap::default()),
            frozen_wipeout_cache: RefCell::new(HashMap::default()),
            frozen_image_cache: RefCell::new(HashMap::default()),
            hidden_cloud_wires: RefCell::new(HashMap::default()),
            point_cloud_cache: RefCell::new(HashMap::default()),
            frozen_mesh_cache: RefCell::new(HashMap::default()),
            viewport_style_override_cache: RefCell::new(None),
            view_rep_reference_cache: RefCell::new(None),
            scale_handle_cache: RefCell::new(None),
            ext_dict_cache: RefCell::new(((u64::MAX, 0), HashMap::default())),
            insert_hatch_cache: RefCell::new(Vec::new()),
            hatch_sources: RefCell::new(None),
            paper_sheet_cache: RefCell::new(HashMap::default()),
            paper_viewport_cache: RefCell::new(HashMap::default()),
            paper_sheet_render_cache: RefCell::new(HashMap::default()),
            paper_sheet_split_cache: RefCell::new(paper::SheetSplitCache::default()),
            styled_wire_cache: RefCell::new(HashMap::default()),
            styled_hatch_cache: RefCell::new(HashMap::default()),
            styled_wire_fill_cache: RefCell::new(HashMap::default()),
            paper_projected_cache: RefCell::new(HashMap::default()),
            constraint_status_cache: Default::default(),
            model_extents_cache: RefCell::new(None),
            dependency_dirty: RefCell::new(HashSet::default()),
            model_wire_extents: RefCell::new(None),
            model_nonwire_bounds: RefCell::new(None),
            model_space_block_cache: std::cell::Cell::new(None),
            entity_block_map_cache: RefCell::new(None),
            block_members_cache: RefCell::new(None),
            leaders_by_annotation_cache: RefCell::default(),
            unindexable_cache: RefCell::new(None),
            layout_type_names_cache: RefCell::new(None),
            layout_names_cache: RefCell::new(None),
            viewport_areas_cache: RefCell::new(None),
            viewport_area_wires_cache: RefCell::new(None),
            scale_picker_cache: RefCell::new(None),
            ucs_names_cache: RefCell::new(None),
            dependency_index_cache: RefCell::new(None),
            associative_hatch_source_cache: RefCell::new(None),
            associative_centermark_source_cache: RefCell::new(None),
            glyph_cache: RefCell::new(None),
            persisted_hidden_cache: std::cell::Cell::new(None),
            document_render_env_cache: RefCell::new(None),
            block_defn_cache: RefCell::new(HashMap::default()),
            model_layer_restore: RefCell::new(None),
            entity_index_cache: RefCell::new(None),
            split_cache: RefCell::new(HashMap::default()),
            base_walk_cut: RefCell::new(None),
            plan_images: RefCell::new(HashMap::default()),
            overlay_cache: RefCell::new(HashMap::default()),
            refedit_base: RefCell::new(None),
            refedit_placements: None,
            frozen_view_hidden: RefCell::new(HashMap::default()),
            stub_expansion_cache: RefCell::new(None),
            viewport_frozen_member_cache: RefCell::new(HashMap::default()),
            frozen_hides_nothing: RefCell::default(),
            #[cfg(test)]
            frozen_member_scans: std::cell::Cell::new(0),
            derived_points: RefCell::new(Vec::new()),
        }
    }
}
