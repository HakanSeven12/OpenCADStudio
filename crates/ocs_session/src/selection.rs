//! What `Session` answers and changes that moved from the scene's
//! `selection.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    /// True when the selection filter is excluding at least one type.
    pub fn selection_filter_active(&self) -> bool {
        !self.selection_set.selection_filter.is_empty()
    }

    /// The table whose cells are selected.
    pub fn table_cells_handle(&self) -> Option<Handle> {
        self.selection_set.table_cells
            .filter(|cells| self.selection_set.selected.contains(&cells.table))
            .map(|cells| cells.table)
    }
}
