//! The SKETCH record increment follows LUNITS and the fit tolerance is a
//! decimal at LUPREC.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn sketch_defaults_follow_the_drawing_units() {
    let mut command = SketchCommand::new(0, 18.0, 0.25);
    command.stage = InputStage::Increment;
    assert_eq!(
        plain(&in_drawing_units(|| command.prompt())),
        "SKETCH  Record increment <1'-6\">:"
    );
    command.stage = InputStage::Tolerance;
    assert_eq!(
        plain(&in_drawing_units(|| command.prompt())),
        "SKETCH  Spline fit tolerance <0.25>:"
    );
}
