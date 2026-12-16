//! The HATCH path width default follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn hatch_path_width_follows_lunits() {
    let mut command = HatchCommand::new(
        rustc_hash::FxHashMap::default(),
        Vec::new(),
        None,
        WorkingPlane::default(),
    );
    command.prefs.width = 6.0;
    command.step = HatchStep::Width;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<6\">"), "{text}");
}

#[test]
fn hatch_mode_line_width_follows_lunits() {
    let mut command = HatchCommand::new(
        rustc_hash::FxHashMap::default(),
        Vec::new(),
        None,
        WorkingPlane::default(),
    );
    command.prefs.path = true;
    command.prefs.width = 6.0;
    let text = plain(&in_drawing_units(|| command.current_mode_text()));
    assert!(text.contains("Width = 6\","), "{text}");
}
