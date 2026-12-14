//! The DIMBASELINE offset default follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn dim_baseline_offset_follows_lunits() {
    let mut command = DimBaselineCommand::new(None, 6.0, false);
    command.offset_pending = true;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<6\">"), "{text}");
    command.offset_override = Some(12.0);
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("1'-0\""), "{text}");
}
