//! The HATCHEDIT pattern scale and angle defaults follow the drawing's
//! units: the scale at LUPREC and the angle in AUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn hatchedit_scale_and_angle_follow_the_drawing_units() {
    let mut command =
        HatcheditCommand::with_handle(Handle::new(7), "ANSI31".into(), 2.5, 30.0, false);
    command.input = Some("scale");
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify a scale for the pattern <2.50>:"
    );
    command.input = Some("angle");
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify an angle for the pattern <30d>:"
    );
}

#[test]
fn hatchedit_readouts_follow_the_drawing_units() {
    let command = HatcheditCommand::with_handle(Handle::new(7), "ANSI31".into(), 2.5, 30.0, false);
    let text = in_drawing_units(|| command.prompt());
    assert!(text.contains("Scale:2.50  Angle:30d  ["), "{text}");
}
