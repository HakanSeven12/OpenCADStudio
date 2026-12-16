//! The COPY base point readout follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn copy_base_point_follows_lunits() {
    let mut command = CopyCommand::new(vec![], vec![]);
    command.step = Step::Placing(DVec3::new(18.0, 6.0, 0.0));
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("1'-6\",6\""), "{text}");
    command.measure = Some(12.0);
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("1'-0\""), "{text}");
    assert!(text.contains("1'-6\",6\""), "{text}");
}

#[test]
fn copytolayer_zero_displacement_follows_lunits() {
    let mut command = CopyCommand::new(vec![], vec![]);
    command.moving_layer_copies = true;
    command.step = Step::Displacement;
    assert_eq!(
        plain(&in_drawing_units(|| command.prompt())),
        "Specify displacement <0\",0\",0\">:"
    );
}
