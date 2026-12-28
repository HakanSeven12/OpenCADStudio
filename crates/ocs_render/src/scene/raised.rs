//! Objects drawn on the drawing plane that a plugin raised only to show them
//! at their true height in 3D (see `ocs_session::raised`).

use document::EntityType;
use ocs_session::raised::Raised;

use crate::entities::transform::WorkingPlane;

/// Where `plane` stands for `entity` when that was raised: a boundary on
/// `plane` runs along the object as if it still lay there.
pub(in crate::scene) fn plane_under(raised: &Raised, entity: &EntityType, plane: WorkingPlane) -> WorkingPlane {
    let mut plane = plane;
    plane.origin.z += raised.rise_of(entity);
    plane
}
