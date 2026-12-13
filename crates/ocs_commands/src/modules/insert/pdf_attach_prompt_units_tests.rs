//! The underlay attach scale default is a decimal at LUPREC and the
//! rotation default follows AUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn attach_scale_and_rotation_follow_the_drawing_units() {
    let mut command = PdfAttachCommand::new(1);
    command.default_scale = 2.5;
    command.step = Step::Scale;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify scale factor or [Unit] <2.50>:"
    );
    LAST_ROTATION.with(|value| *value.lock().unwrap() = 90.0);
    command.step = Step::Rotation;
    let text = in_drawing_units(|| command.prompt());
    LAST_ROTATION.with(|value| *value.lock().unwrap() = 0.0);
    assert_eq!(text, "Specify rotation <90d>:");
}
