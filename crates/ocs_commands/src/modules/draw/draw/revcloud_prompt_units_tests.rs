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

#[test]
fn revcloud_arc_length_range_follows_lunits() {
    let command = RevCloudCommand::new(18.0, true);
    let (min, max) = cloud::chord_range(18.0, command.variance());
    let text = plain(&in_drawing_units(|| command.header_line()));
    for value in [min, max] {
        let shown = in_drawing_units(|| crate::entities::prompt_values::length(value));
        assert!(shown.ends_with('"'), "{shown}");
        assert!(text.contains(&format!("length: {shown} ")), "{text}");
    }
}
