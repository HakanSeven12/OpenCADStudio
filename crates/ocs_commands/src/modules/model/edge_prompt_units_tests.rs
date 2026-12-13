//! The FILLETEDGE and CHAMFEREDGE prompt defaults follow the drawing's units,
//! not a fixed four decimals.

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
fn filletedge_radius_default_follows_lunits() {
    let mut command = SolidEdgeCommand::new(EdgeOperation::Fillet, None, Vec::new(), [0.0; 4]);
    command.default_value = 18.0;
    command.step = EdgeStep::Radius;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Enter fillet radius or [Expression] <1'-6\">:"
    );
    command.value_return = EdgeStep::PreviewConfirm;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify Radius or [Expression] <1'-6\">:"
    );
}

#[test]
fn chamferedge_distance_defaults_follow_lunits() {
    let mut command = SolidEdgeCommand::new_chamfer(None, Vec::new(), [0.0; 4], (18.0, 6.0));
    command.step = EdgeStep::ChamferDistance1;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify Distance1 or [Expression] <1'-6\">:"
    );
    command.step = EdgeStep::ChamferDistance2;
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Specify Distance2 or [Expression] <6\">:"
    );
}
