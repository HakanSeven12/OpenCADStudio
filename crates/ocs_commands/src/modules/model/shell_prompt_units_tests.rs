//! The SHELL prompt default follows the drawing's units, not a fixed three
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
fn shell_distance_default_follows_lunits() {
    let mut command = ShellCommand::direct(None);
    command.default_distance = 12.5;
    command.step = ShellStep::Distance;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify the shell offset distance <1'-0 1/2\">:"
    );
}
