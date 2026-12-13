//! The STRETCH base point readout follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn stretch_base_point_follows_lunits() {
    let mut command = StretchCommand::new(vec![], vec![]);
    command.step = Step::Target {
        base: DVec3::new(18.0, 6.0, 0.0),
    };
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "STRETCH  Specify new point  [base 1'-6\",6\"]:"
    );
}
