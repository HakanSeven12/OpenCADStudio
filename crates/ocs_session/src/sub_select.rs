//! What `Session` answers and changes that moved from the scene's
//! `sub_select.rs`: it reads and writes only the session.

use crate::*;
use std::collections::BTreeSet;
use document::Handle;

/// The bit that marks a picked solid part as an edge rather than a face.
pub const SUB_PART_EDGE: u32 = 1 << 31;

/// The bit that marks a picked part, of a solid, a mesh or a polyline, as a
/// vertex.
pub const SUB_PART_VERTEX: u32 = 1 << 30;

/// Whether picked part `key` of a solid or a mesh is a face.
pub fn is_face_part(key: u32) -> bool {
    key & (SUB_PART_EDGE | SUB_PART_VERTEX) == 0
}

/// SELECTIONMODES: the parts of objects a sub-object pick takes, as a sum of
/// the bits below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubModes(pub u8);

impl SubModes {
    /// Edges of solids and meshes, segments of polylines.
    pub const EDGES: u8 = 1;
    pub const FACES: u8 = 2;
    /// Closed areas between objects, found under the cursor.
    pub const BOUNDARIES: u8 = 4;
    pub const VERTICES: u8 = 8;
    pub const ALL: u8 = 15;

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

/// A closed area picked as a sub-object: the point it was found at and its
/// outline.
#[derive(Clone, Debug, PartialEq)]
pub struct PickedBoundary {
    pub at: [f64; 3],
    pub outline: Vec<Vec<[f64; 3]>>,
}

impl Session {
    /// The picked faces, edges and vertices of a selected solid or mesh, if only part of it is.
    pub fn picked_parts(&self, handle: Handle) -> Option<&std::collections::BTreeMap<u32, [f64; 3]>> {
        self.selection_set.selected
            .contains(&handle)
            .then(|| self.selection_set.sub_parts.get(&handle))
            .flatten()
    }

    /// The picked segments, and vertices (with [`SUB_PART_VERTEX`] set), of a
    /// selected polyline, if only part of it is.
    pub fn picked_segments(&self, handle: Handle) -> Option<&BTreeSet<usize>> {
        self.selection_set.selected
            .contains(&handle)
            .then(|| self.selection_set.sub_segments.get(&handle))
            .flatten()
    }
}
