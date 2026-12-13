//! The MLINE scale default is a decimal at LUPREC.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn mline_scale_follows_luprec() {
    let mut command = MlineCommand::with_styles(Vec::new(), "STANDARD", 2.0, 0);
    command.step = Step::Scale;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "MLINE  Enter scale factor <2.00>:"
    );
}
