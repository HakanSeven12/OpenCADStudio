//! The BACTION distance multiplier default is a decimal at LUPREC.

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
