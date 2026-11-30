//! What `Session` answers and changes that moved from the scene's
//! `centerline.rs`: it reads and writes only the session.

use crate::*;
use document::entities::CenterLineAssociation;
use ocs_geom::geom2d::{centerline_between, Line as KernelLine};

impl Session {
    /// (is a centre mark, is associated) of centre object `handle`.
    pub fn center_object_state(&self, handle: Handle) -> Option<(bool, bool)> {
        let EntityType::Line(line) = self.document.get_entity(handle)? else {
            return None;
        };
        if let Some(mark) =
            document::entities::CenterMarkAssociation::read(&line.common.extended_data)
        {
            return Some((true, mark.associated));
        }
        CenterLineAssociation::read(&line.common.extended_data)
            .map(|association| (false, association.associated))
    }

    /// The drawing's layer names, for the centre commands' `?` listing.
    pub fn layer_names_for_center(&self) -> Vec<String> {
        self.document
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect()
    }
}
