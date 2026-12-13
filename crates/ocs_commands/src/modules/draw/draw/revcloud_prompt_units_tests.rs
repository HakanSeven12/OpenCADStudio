//! The REVCLOUD arc length default follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn revcloud_arc_length_follows_lunits() {
    let mut command = RevCloudCommand::new(18.0, true);
    command.stage = Stage::ArcLength(None);
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<1'-6\">"), "{text}");
}
