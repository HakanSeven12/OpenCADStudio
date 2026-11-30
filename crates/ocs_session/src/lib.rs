//! Open CAD Studio's drawing session: the document being edited and where
//! in it the user works (the current layout and the entered viewport). The
//! scene renders a session and the commands edit one; the session itself
//! knows nothing of either.

use document::{Document, Handle};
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
}

impl Session {
    pub fn new() -> Self {
        Self {
            document: Document::new(),
            layer_table_dirty: false,
            current_layout: "Model".to_string(),
            active_viewport: None,
            selection_set: SelectionSet::new(),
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
