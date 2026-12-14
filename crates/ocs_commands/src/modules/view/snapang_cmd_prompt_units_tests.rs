//! The SNAPANG default follows AUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn snapang_default_follows_aunits() {
    let command = SnapAngCommand::new(30.0);
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Enter new value for SNAPANG <30d>:"
    );
}
