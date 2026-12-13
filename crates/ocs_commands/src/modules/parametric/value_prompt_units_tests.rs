//! The distance constraint prompt defaults follow the drawing's LUNITS and
//! LUPREC, not a fixed four decimals.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

fn distance_command(is_circle: bool, mode: DistanceMode) -> DistanceConstraintCommand {
    DistanceConstraintCommand {
        command_name: "DCLINEAR",
        handle: Handle::new(1),
        is_circle,
        mode,
        default_value: 18.0,
        default_x: 12.0,
        default_y: 6.0,
        known_param_names: Vec::new(),
    }
}

#[test]
fn distance_constraint_defaults_follow_lunits() {
    let cases = [
        (
            true,
            DistanceMode::Diameter,
            "Specify diameter <3'-0\"> or [Radius]: ",
        ),
        (
            true,
            DistanceMode::Radius,
            "Specify distance <1'-6\"> or [Diameter]: ",
        ),
        (false, DistanceMode::X, "Specify X distance <1'-0\">: "),
        (false, DistanceMode::Y, "Specify Y distance <6\">: "),
        (
            false,
            DistanceMode::Aligned,
            "Specify distance <1'-6\"> or [Xdistance/Ydistance]: ",
        ),
    ];
    for (is_circle, mode, expected) in cases {
        let command = distance_command(is_circle, mode);
        assert_eq!(in_drawing_units(|| command.prompt()), expected);
    }
}
