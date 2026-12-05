//! What `Session` answers and changes that moved from the scene's
//! `sub_select.rs`: it reads and writes only the session.

use crate::*;
use std::collections::BTreeSet;
use document::Handle;

/// The bit that marks a picked solid part as an edge rather than a face.
pub const SUB_PART_EDGE: u32 = 1 << 31;

impl Session {
    /// The picked faces and edges of a selected solid, if only part of it is.
    pub fn picked_parts(&self, handle: Handle) -> Option<&std::collections::BTreeMap<u32, [f64; 3]>> {
        self.selection_set.selected
            .contains(&handle)
            .then(|| self.selection_set.sub_parts.get(&handle))
            .flatten()
    }

    /// The picked segments of a selected polyline, if only part of it is.
    pub fn picked_segments(&self, handle: Handle) -> Option<&BTreeSet<usize>> {
        self.selection_set.selected
            .contains(&handle)
            .then(|| self.selection_set.sub_segments.get(&handle))
            .flatten()
    }
}
