//! What `Session` answers and changes that moved from the scene's
//! `dimension_assoc.rs`: it reads and writes only the session.

use crate::*;
use document::objects::{
    AssocDimensionAssociation, AssocDimensionReference, AssociativeData, AssociativeObject,
    ObjectType,
};
use document::types::{Handle, Transform, Vector3};

impl Session {
    /// The DIMASSOC payload attached to `dimension`, if there is one.
    pub fn dimension_association(&self, dimension: Handle) -> Option<&AssocDimensionAssociation> {
        self.document.objects.values().find_map(|object| {
            let ObjectType::Associative(object) = object else {
                return None;
            };
            let AssociativeData::DimensionAssociation(association) = &object.data else {
                return None;
            };
            (association.dimension == dimension).then_some(association)
        })
    }
}
