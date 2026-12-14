//! The LIMITS corner defaults follow LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn limits_corners_follow_lunits() {
    let mut command = LimitsCommand::new(DVec2::new(0.0, 0.0), DVec2::new(144.0, 96.0));
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<0\",0\">"), "{text}");
    command.step = LimitsStep::OppositeCorner(DVec2::ZERO);
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<12'-0\",8'-0\">"), "{text}");
}
