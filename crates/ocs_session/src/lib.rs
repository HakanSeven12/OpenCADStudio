//! Open CAD Studio's drawing session: the document being edited and where
//! in it the user works (the current layout and the entered viewport). The
//! scene renders a session and the commands edit one; the session itself
//! knows nothing of either.

pub mod named_parameters;
pub mod parametric_constraints;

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
}

impl Session {
    pub fn new() -> Self {
        Self {
            document: Document::new(),
            layer_table_dirty: false,
            current_layout: "Model".to_string(),
            active_viewport: None,
            selection_set: SelectionSet::new(),
            undo_recording: None,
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
    /// segment indices.
    pub sub_segments: HashMap<Handle, std::collections::BTreeSet<usize>>,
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
}

impl SelectionSet {
    pub fn new() -> Self {
        Self {
            selected: HashSet::default(),
            previous_selected: Vec::new(),
            sub_segments: HashMap::default(),
            selected_order: Vec::new(),
            selected_constraint: None,
            table_cells: None,
            selection_filter: HashSet::default(),
            selection_generation: 0,
            selection_fingerprint_dirty: false,
        }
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
    ) -> (
        Vec<(Handle, Option<Arc<EntityType>>)>,
        Vec<(Handle, Option<ObjectType>)>,
        Vec<(
            parametric_constraints::ParametricScope,
            parametric_constraints::ParametricConstraintSet,
        )>,
        Option<named_parameters::ParameterTable>,
        Vec<(Handle, bool)>,
    ) {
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
