//! The ground a drawing is made on: a terrain, an aerial photo, a point cloud.
//!
//! An object carries the mark in its own extended data, so it survives a copy,
//! a block, a reference and the file.

use document::entities::{EntityCommon, Insert};
use document::xdata::XDataValue;
use document::EntityType;

/// The registered application whose extended data marks an object as ground:
/// a first value of 1 (group 1070).
pub const BACKDROP_APP: &str = "OCS_BACKDROP";

/// Whether `entity` is ground the drawing lies on: seen straight from above it
/// hides nothing of the drawing, whatever its height (draw_order.wgsl).
pub(in crate::scene) fn is_backdrop(entity: &EntityType) -> bool {
    is_marked(entity.common())
}

fn is_marked(common: &EntityCommon) -> bool {
    common
        .extended_data
        .get_record(BACKDROP_APP)
        .is_some_and(|record| matches!(record.values.first(), Some(XDataValue::Integer16(1))))
}

/// The same for a member of a block: marked itself, or placed by an insert
/// that is.
pub(in crate::scene) fn is_backdrop_in(entity: &EntityType, path: &[Insert]) -> bool {
    is_backdrop(entity)
        || path.iter().any(|insert| is_marked(&insert.common))
}
