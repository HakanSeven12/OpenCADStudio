//! Open CAD Studio's drawing session: the document being edited and where
//! in it the user works (the current layout and the entered viewport). The
//! scene renders a session and the commands edit one; the session itself
//! knows nothing of either.

pub mod named_parameters;
pub mod parametric_constraints;
pub mod attached_graphics;
pub mod raised;
pub mod reference_only;
pub mod plugin_layers;
pub mod annotative;
pub mod table_fields;
pub mod block_metadata;
pub mod clipboard;
pub mod block_authoring;
pub mod copy_fixups;
pub mod copy_entities;
pub mod attributes;
mod block_visibility;
mod blocks;
mod ucs_icon;
mod centerline;
mod dimension_assoc;
mod app_ids;
mod groups;
mod images;
mod undo_recording;
pub mod native_edits;
mod plot_settings;
pub use plot_settings::{plot_transparency, StoredPageSetup};
mod limits;
mod solid_history;
mod viewports;
mod display;
mod reveal;
pub mod review_notes;
pub mod keynotes;
pub mod scale_list;
mod layout_state;
mod selection;
mod sub_select;
pub mod view_template_import;
pub mod view_templates;
pub use sub_select::{is_face_part, PickedBoundary, SubModes, SUB_PART_EDGE, SUB_PART_VERTEX};

use ocs_model::entities;

use document::objects::ObjectType;
use document::{Document, EntityType, Handle};
use std::sync::Arc;
use ocs_model::entities::object::ConstraintId;
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

/// The drawing session: the document, the layout and viewport being worked in,
/// and whether the layer table changed under the UI.
pub struct Session {
    /// The CAD document — single source of truth for all entities.
    pub document: Document,
    /// Set when an entity creation or update automatically registers a novel
    /// layer into the document layer table, signalling the UI to refresh.
    pub layer_table_dirty: bool,
    /// Active layout name — "Model" or a paper space layout name.
    pub current_layout: String,
    /// The viewport that is currently "entered" (MSPACE mode).
    /// `None` = paper space editing (PSPACE). Only meaningful when
    /// `current_layout != "Model"`.
    pub active_viewport: Option<Handle>,
    /// What is selected (`SelectionSet`).
    pub selection_set: SelectionSet,
    /// Active delta-undo recording, or `None` when no entity-only command is
    /// capturing. Populated by the five mutation primitives via
    /// the scene's `record_undo_before`; consumed by the app (`take_undo_recording`)
    /// to build a cheap history delta instead of a full document clone. See
    /// [`UndoRecording`].
    pub undo_recording: Option<UndoRecording>,
    /// Runtime parametric constraint sets decoded from standard graph scopes.
    pub parametric_constraints: Vec<parametric_constraints::ParametricConstraintSet>,
    /// Document-wide named-parameter and expression table decoded from
    /// standard associative variables.
    pub named_parameters: named_parameters::ParameterTable,
    /// What this session hides or shows apart from the drawing's own
    /// visibility (`Visibility`).
    pub visibility: Visibility,
    /// What the drawing's corridors draw since they were rebuilt.
    pub rebuilds: ocs_model::entities::corridor::Rebuilds,
    /// Extension dictionaries of objects erased in this session. They stay in
    /// the document, so undo and OOPS find them; a save leaves out those that
    /// no object has (`Scene::document_for_save_with`).
    pub erased_dictionaries: rustc_hash::FxHashSet<Handle>,
    /// The last whole-object edits, for plugins (`NativeEdits`).
    pub native_edits: native_edits::NativeEdits,
    /// Layout objects found by name lately (`find_layout`). Only a hint,
    /// re-checked on every read.
    layout_hints: std::cell::Cell<[Handle; 4]>,
}

impl Session {
    /// The Layout object whose name `matches`. A remembered handle is used
    /// only after checking it is still a Layout whose name matches; otherwise
    /// every object is walked as before. Layout lookups run several times per
    /// frame and per message, and the walk costs milliseconds on drawings with
    /// hundreds of thousands of objects (#3992).
    pub fn find_layout(
        &self,
        matches: impl Fn(&str) -> bool,
    ) -> Option<(Handle, &document::objects::Layout)> {
        let mut hints = self.layout_hints.get();
        for handle in hints {
            if let Some(ObjectType::Layout(layout)) = self.document.objects.get(&handle) {
                if matches(&layout.name) {
                    return Some((handle, layout));
                }
            }
        }
        let found = self.document.objects.iter().find_map(|(handle, object)| match object {
            ObjectType::Layout(layout) if matches(&layout.name) => Some((*handle, &**layout)),
            _ => None,
        });
        if let Some((handle, _)) = found {
            hints.rotate_right(1);
            hints[0] = handle;
            self.layout_hints.set(hints);
        }
        found
    }

    pub fn new() -> Self {
        Self {
            document: Document::new(),
            layer_table_dirty: false,
            current_layout: "Model".to_string(),
            active_viewport: None,
            selection_set: SelectionSet::new(),
            undo_recording: None,
            parametric_constraints: Vec::new(),
            named_parameters: named_parameters::ParameterTable::new(),
            visibility: Visibility::new(),
            rebuilds: Default::default(),
            erased_dictionaries: Default::default(),
            native_edits: Default::default(),
            layout_hints: std::cell::Cell::new([Handle::NULL; 4]),
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

/// What is selected in the drawing: the entities in the order they were picked,
/// the previous selection, the sub-segments and the constraint picked, the
/// table cells, the selection filter, and the generation the views key on.
pub struct SelectionSet {
    /// Currently selected entity handles.
    pub selected: HashSet<Handle>,
    /// The selection as it stood when the last command started, so
    /// SELECTPREVIOUS can hand it back. Kept in pick order.
    pub previous_selected: Vec<Handle>,
    /// Polylines only part of which is selected (Ctrl+click): the picked
    /// segment indices, and vertices with [`SUB_PART_VERTEX`] set.
    pub sub_segments: HashMap<Handle, std::collections::BTreeSet<usize>>,
    /// Solids and meshes only part of which is selected (Ctrl+click): each
    /// picked face, edge or vertex by its index (an edge's with
    /// [`SUB_PART_EDGE`] set, a vertex's with [`SUB_PART_VERTEX`]) and the
    /// point it was picked at.
    pub sub_parts: HashMap<Handle, std::collections::BTreeMap<u32, [f64; 3]>>,
    /// Closed areas picked as sub-objects (SELECTIONMODES 4), for the next
    /// command that takes one.
    pub boundaries: Vec<PickedBoundary>,
    pub selected_order: Vec<Handle>,
    /// The parametric-constraint glyph currently selected in the viewport.
    /// Entity selection changes clear it so the two selections stay exclusive.
    pub selected_constraint: Option<ConstraintId>,
    /// Cells picked inside a table (the table itself is then in `selected`
    /// but draws neither its highlight nor its grips).
    pub table_cells: Option<TableCellSelection>,
    /// Selection filter: entity-type names excluded from interactive picking.
    /// Empty = every type is selectable.
    pub selection_filter: HashSet<String>,
    /// Incremented when the selection / hover-highlight set changes WITHOUT a
    /// geometry change. The wire tessellation is selection-independent, so a
    /// pick only refreshes the GPU xray overlay (cheap) instead of bumping
    /// `geometry_epoch` and re-tessellating the whole model.
    pub selection_generation: u64,
    pub selection_fingerprint_dirty: bool,
    /// Version of entity membership, independent of cursor hover.
    pub membership_generation: u64,
}

impl SelectionSet {
    pub fn new() -> Self {
        Self {
            selected: HashSet::default(),
            previous_selected: Vec::new(),
            sub_segments: HashMap::default(),
            sub_parts: HashMap::default(),
            boundaries: Vec::new(),
            selected_order: Vec::new(),
            selected_constraint: None,
            table_cells: None,
            selection_filter: HashSet::default(),
            selection_generation: 0,
            selection_fingerprint_dirty: false,
            membership_generation: 0,
        }
    }
}

impl Default for SelectionSet {
    fn default() -> Self {
        Self::new()
    }
}

/// Cells picked in one table: the cell the pick started from and the one it
/// reaches (a Shift+click or a drag moves the second).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableCellSelection {
    pub table: Handle,
    pub anchor: (usize, usize),
    pub end: (usize, usize),
}

impl TableCellSelection {
    /// Top row, left column, bottom row, right column.
    pub fn range(&self) -> (usize, usize, usize, usize) {
        (
            self.anchor.0.min(self.end.0),
            self.anchor.1.min(self.end.1),
            self.anchor.0.max(self.end.0),
            self.anchor.1.max(self.end.1),
        )
    }
}

/// What [`UndoRecording::into_recorded_images`] hands back: the before-images
/// of the entities, objects and parametric constraints, the parameter table,
/// and each reference designation, in that order.
pub type RecordedImages = (
    Vec<(Handle, Option<Arc<EntityType>>)>,
    Vec<(Handle, Option<ObjectType>)>,
    Vec<(
        parametric_constraints::ParametricScope,
        parametric_constraints::ParametricConstraintSet,
    )>,
    Option<named_parameters::ParameterTable>,
    Vec<(Handle, bool)>,
);

/// While an entity-only undoable command runs, this captures the pre-mutation
/// image of every entity the five mutation primitives (add / update / erase /
/// transform / copy) touch, so the app can build a cheap **delta**-undo entry
/// instead of cloning the whole ~800k-entity document (~46 ms). The small set
/// of object-map entries changed by ordinary entity operations (groups and
/// raster-image definitions) is captured alongside the entities. `poisoned`
/// remains the fallback for broader structure changes such as a brand-new
/// layer or a `*D` block record.
#[derive(Default)]
pub struct UndoRecording {
    /// First-touch before-image per handle (the first write for a handle wins,
    /// so repeated touches within one command keep the true pre-command state).
    /// A value of `None` marks an entity *added* by the command (no prior
    /// state). `order` preserves first-touch order for a deterministic delta.
    pub before: HashMap<Handle, Option<Arc<EntityType>>>,
    pub order: Vec<Handle>,
    /// First-touch before-images for the exact document.objects entries changed
    /// by the command. `None` denotes a newly-created object.
    pub object_before: HashMap<Handle, Option<ObjectType>>,
    pub object_order: Vec<Handle>,
    /// First-touch before-images of every parametric-constraint scope a command
    /// changed (e.g. ERASE removing an entity's constraints along with it via
    /// `refresh_parametric_constraints`'s deletion policy). `parametric_constraints`
    /// lives on `Scene`, not in `document`/`document.objects`, so neither
    /// directory above ever sees this change — it needs its own directory.
    /// Unlike the two above, there is no "didn't exist before" case: a
    /// scope's `Vec` entry, once created, is never removed.
    pub parametric_constraints_before: HashMap<
        parametric_constraints::ParametricScope,
        parametric_constraints::ParametricConstraintSet,
    >,
    pub parametric_constraints_order: Vec<parametric_constraints::ParametricScope>,
    pub named_parameters_before: Option<named_parameters::ParameterTable>,
    /// First-touch before-images of reference-only designations (API v9)
    /// changed by the command — almost always empty. The designation set
    /// lives on `Scene`, not in the document, so like
    /// `parametric_constraints_before` it needs its own channel. Erasing a
    /// designated entity drops its set entry here so undo restores entity
    /// and designation together.
    pub reference_designations_before: Vec<(Handle, bool)>,
    pub poisoned: bool,
    /// The undo entry of this recording also puts back the block records, so
    /// members that a command takes out of a block or adds to it are to be
    /// recorded one by one.
    pub structure_kept: bool,
}

impl UndoRecording {
    /// The command touched non-entity state a pure-entity delta can't restore.
    pub fn is_poisoned(&self) -> bool {
        self.poisoned
    }

    /// No entity, object, constraint, or parameter state was recorded.
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
            && self.object_order.is_empty()
            && self.parametric_constraints_order.is_empty()
            && self.named_parameters_before.is_none()
            && self.reference_designations_before.is_empty()
    }

    /// Consume the recording directories in deterministic first-touch
    /// order. A `None` image means the entity/object was added by the
    /// command; every parametric-constraint scope's before-image is a real
    /// `ParametricConstraintSet` (its `Vec` entry, once created, is never
    /// removed, so there is no "didn't exist before" case there).
    pub fn into_recorded_images(
        mut self,
    ) -> RecordedImages {
        let entities = self
            .order
            .drain(..)
            .map(|h| (h, self.before.remove(&h).flatten()))
            .collect();
        let objects = self
            .object_order
            .drain(..)
            .map(|h| (h, self.object_before.remove(&h).flatten()))
            .collect();
        let parametric_constraints = self
            .parametric_constraints_order
            .drain(..)
            .filter_map(|scope| {
                self.parametric_constraints_before
                    .remove(&scope)
                    .map(|before| (scope, before))
            })
            .collect();
        let reference_designations = std::mem::take(&mut self.reference_designations_before);
        (
            entities,
            objects,
            parametric_constraints,
            self.named_parameters_before,
            reference_designations,
        )
    }

    /// Entity-only convenience used by the focused Scene delta tests.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn into_before_images(self) -> Vec<(Handle, Option<Arc<EntityType>>)> {
        self.into_recorded_images().0
    }
}

/// What the session hides or shows beyond the drawing's own layers: block
/// visibility states and construction geometry, object isolation, LAYWALK,
/// reference-only designations, the MText editor's hidden entity and the
/// entities REFEDIT keeps.
pub struct Visibility {
    /// The review notes whose status is resolved, kept in step with the
    /// drawing when an edit, an undo or an open changes it. They draw dimmed.
    pub resolved_notes: rustc_hash::FxHashSet<Handle>,
    /// The "Hide resolved notes" option: resolved notes neither draw nor
    /// pick. Session state from the user's settings; never written to DWG/DXF.
    pub hide_resolved_notes: bool,
    /// The visibility state each dynamic block shows in the Block Editor,
    /// by block record.
    pub visibility_states: HashMap<Handle, usize>,
    pub block_visibility_reveal: bool,
    pub block_construction_hidden: rustc_hash::FxHashSet<Handle>,
    /// Session-only ISOLATEOBJECTS / HIDEOBJECTS state. Never written to DWG/DXF.
    pub object_isolation: ObjectIsolationState,
    /// Session-only reveal of a saved selection set's members (the Selection
    /// Sets palette's "Show hidden and locked"): they draw although their
    /// state hides them, and their layer lock does not apply. Never written
    /// to DWG/DXF; no undo step.
    pub revealed: rustc_hash::FxHashSet<Handle>,
    /// Session-only LAYWALK per-space visible-layer sets. In-memory only;
    /// never serialized and never touches the layer table, so undo is
    /// unaffected and a document replace drops it with the rest of the
    /// transient visibility.
    pub layer_walk: LayerWalkState,
    /// Scene-scoped reference-only designations (API v9): plugin-owned
    /// display geometry the built-in edit paths refuse. In-memory only,
    /// keyed by handle, lives and dies with this scene — never written to
    /// DWG/DXF (see `scene::reference_only`).
    pub reference_only: reference_only::ReferenceOnlyDesignation,
    /// Graphics plugins show with existing objects (API v89): in-memory only,
    /// never written to DWG/DXF (see [`attached_graphics`]).
    pub attached_graphics: attached_graphics::AttachedStore,
    /// Objects plugins raised only to show them in 3D (API v112): in-memory
    /// only, never written to DWG/DXF (see [`raised`]).
    pub raised: raised::Raised,
    /// Layers whose texts plugins have drawn with a halo (API v113): in-memory
    /// only, never written to DWG/DXF (see [`plugin_layers`]).
    pub text_halos: plugin_layers::PluginLayers,
    /// Layers plugins hide on the Model tab alone (API v121): in-memory only,
    /// never written to DWG/DXF.
    pub model_hidden: plugin_layers::PluginLayers,
    /// The layers the Model tab shows because of `model_hidden`, a layer walk
    /// there counted in; `None` while no plugin hides one.
    pub model_shown: Option<HashSet<Handle>>,
    /// Existing MTEXT replaced by an in-place editor draft.
    pub mtext_editor_hidden: Option<Handle>,
    /// During in-place block edit (REFEDIT), the handles of the entities being
    /// edited. Everything else is rendered faded toward the background so the
    /// edited geometry stands out while the surrounding drawing stays visible
    /// for context. `None` = not editing. (#136)
    pub refedit_keep: Option<HashSet<Handle>>,
    /// REFEDIT locks the objects outside the working set (`refedit_keep`).
    pub refedit_lock: bool,
    /// The reference REFEDIT checked out: its working copies stand in for
    /// it, so it is not drawn (an erased copy would leave its original
    /// behind as a ghost).
    pub refedit_hidden: Option<Handle>,
}

/// What a drawing pass knows of single objects beside the document.
#[derive(Clone, Copy)]
pub struct EntityMarks<'a> {
    /// The reference-only objects, whose wires let a click through.
    pub reference_only: &'a rustc_hash::FxHashSet<Handle>,
    /// The graphics plugins show with objects.
    pub attached: Option<&'a attached_graphics::AttachedStore>,
    /// The layers whose texts have a halo.
    pub text_halos: Option<&'a plugin_layers::LayerNames>,
}

impl Visibility {
    pub fn marks(&self) -> EntityMarks<'_> {
        EntityMarks {
            reference_only: self.reference_only.handles(),
            attached: (!self.attached_graphics.is_empty()).then_some(&self.attached_graphics),
            text_halos: Some(&**self.text_halos.layers()).filter(|layers| !layers.is_empty()),
        }
    }

    pub fn new() -> Self {
        Self {
            visibility_states: HashMap::default(),
            object_isolation: ObjectIsolationState::default(),
            revealed: Default::default(),
            layer_walk: LayerWalkState::default(),
            reference_only: Default::default(),
            attached_graphics: Default::default(),
            raised: Default::default(),
            text_halos: Default::default(),
            model_hidden: Default::default(),
            model_shown: None,
            mtext_editor_hidden: None,
            refedit_keep: None,
            refedit_lock: false,
            refedit_hidden: None,
            block_visibility_reveal: false,
            block_construction_hidden: Default::default(),
            resolved_notes: Default::default(),
            hide_resolved_notes: false,
        }
    }
}

impl Default for Visibility {
    fn default() -> Self {
        Self::new()
    }
}

/// Session-only object visibility used by ISOLATEOBJECTS / HIDEOBJECTS.
///
/// This is deliberately separate from `EntityCommon::invisible`: that DXF
/// property belongs to the drawing (and dynamic-block visibility states),
/// whereas object isolation must never be serialized.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectIsolationState {
    /// Objects explicitly hidden with HIDEOBJECTS.
    pub hidden: HashSet<Handle>,
    /// Objects retained by ISOLATEOBJECTS. `None` means no isolate filter.
    pub keep: Option<HashSet<Handle>>,
}

impl ObjectIsolationState {
    pub fn hides(&self, handle: Handle) -> bool {
        self.hidden.contains(&handle)
    }

    pub fn is_active(&self) -> bool {
        !self.hidden.is_empty() || self.keep.is_some()
    }
}

/// Session-only LAYWALK visibility override, keyed by drawing space
/// (see `Scene::interaction_space_key_pub`): while a space has a walk set,
/// entities whose layer is not in the set are hidden there — like
/// per-viewport freeze, but in memory only. The layer table is never
/// touched, so the drawing stays clean and undo is unaffected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayerWalkState {
    pub visible: HashMap<u64, HashSet<Handle>>,
}
