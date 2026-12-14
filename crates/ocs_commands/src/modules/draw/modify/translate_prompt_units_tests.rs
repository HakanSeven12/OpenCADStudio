//! The MOVE base point readout follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn move_base_point_follows_lunits() {
    let mut command = MoveCommand::new(vec![], vec![]);
    command.step = Step::Target(DVec3::new(18.0, 6.0, 0.0));
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("1'-6\",6\""), "{text}");
}
