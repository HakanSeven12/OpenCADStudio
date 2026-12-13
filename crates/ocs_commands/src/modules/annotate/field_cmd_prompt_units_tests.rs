//! The FIELD text height default follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn field_height_follows_lunits() {
    let mut command =
        FieldPlaceCommand::new(String::new(), Default::default(), "Standard".into(), 4.5);
    command.step = Step::Height;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify height <4 1/2\">:"
    );
}
