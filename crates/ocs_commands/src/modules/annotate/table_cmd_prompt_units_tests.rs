//! The -TABLE cell width default follows LUNITS and keeps zero inches.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn table_cell_width_follows_lunits() {
    let mut command = TableCommand::command_line(None, Vec::new(), Vec::new(), false);
    command.cell_width = 12.0;
    command.step = Step::Width { window: false };
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.ends_with("Enter cell width <1'-0\">:"), "{text}");
}
