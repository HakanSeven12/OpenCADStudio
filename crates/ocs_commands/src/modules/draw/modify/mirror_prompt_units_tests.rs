//! The MIRROR first point readout follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn mirror_first_point_follows_lunits() {
    let mut command = MirrorCommand::new(vec![], vec![], vec![], false);
    command.step = Step::P2(DVec3::new(18.0, 6.0, 0.0));
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "MIRROR  Specify second point  [p1=1'-6\",6\"]:"
    );
}
