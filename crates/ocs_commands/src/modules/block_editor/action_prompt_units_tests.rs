//! The BACTION distance multiplier default is a decimal at LUPREC, and the
//! angle offset default follows AUNITS, as the typed offset does.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn baction_multiplier_follows_luprec() {
    let document = Document::new();
    let mut command = ActionCommand::new(0, Handle::NULL, None, &document);
    command.multiplier = 1.5;
    command.override_input = Some(true);
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "BACTION  Enter distance multiplier <1.50>:"
    );
}

#[test]
fn baction_angle_offset_follows_aunits() {
    let document = Document::new();
    let mut command = ActionCommand::new(0, Handle::NULL, None, &document);
    command.angle_offset = 45f64.to_radians();
    command.override_input = Some(false);
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "BACTION  Enter angle offset <45d>:"
    );
}
