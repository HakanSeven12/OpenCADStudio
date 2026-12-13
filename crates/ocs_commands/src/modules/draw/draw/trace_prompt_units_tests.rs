//! The TRACE width default follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn trace_width_follows_lunits() {
    let mut command = TraceCommand::new();
    command.width = 1.5;
    assert_eq!(
        plain(&in_drawing_units(|| command.prompt())),
        "TRACE  Specify trace width <1 1/2\">:"
    );
}
