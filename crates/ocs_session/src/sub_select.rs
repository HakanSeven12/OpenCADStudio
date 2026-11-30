//! What `Session` answers and changes that moved from the scene's
//! `sub_select.rs`: it reads and writes only the session.

use crate::*;
use std::collections::BTreeSet;
use document::{EntityType, Handle};

impl Session {
    /// The picked segments of a selected polyline, if only part of it is.
    pub fn picked_segments(&self, handle: Handle) -> Option<&BTreeSet<usize>> {
        self.selection_set.selected
            .contains(&handle)
            .then(|| self.selection_set.sub_segments.get(&handle))
            .flatten()
    }
}
