//! The POLYSOLID prompt defaults follow the drawing's units, not a fixed four
//! decimals.

use super::*;
use crate::entities::common::{set_unit_context, unit_context, UnitContext};

/// `prompt` in a drawing with architectural lengths to 1/4" (LUNITS 4,
/// LUPREC 2), angles in degrees, minutes and seconds (AUNITS 1, AUPREC 0)
/// and DIMZIN 0, which a dimension uses to drop zero inches (`1'`) but a
/// prompt default does not (`1'-0"`).
/// The thread's own unit settings come back afterwards.
fn in_drawing_units(prompt: impl FnOnce() -> String) -> String {
    let saved = unit_context();
    set_unit_context(UnitContext {
        lunits: 4,
        luprec: 2,
        aunits: 1,
        auprec: 0,
        dimzin: 0,
        ..saved
    });
    let text = prompt();
    set_unit_context(saved);
    text
}

#[test]
fn polysolid_defaults_follow_lunits() {
    let mut command = PolysolidCommand::new(None);
    command.height = 80.0;
    command.width = 6.0;
    command.step = Step::Height;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify height <6'-8\">:"
    );
    command.step = Step::Width;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify width <6\">:"
    );
}

#[test]
fn polysolid_settings_line_follows_lunits() {
    let mut command = PolysolidCommand::new(None);
    command.height = 80.0;
    command.width = 6.0;
    command.step = Step::Start;
    let text = in_drawing_units(|| command.prompt());
    assert!(
        text.starts_with("POLYSOLID  Height = 6'-8\", Width = 6\", Justification = "),
        "{text}"
    );
}
