//! The HELIX prompt defaults follow the drawing's units: radii, height and
//! turn height in LUNITS, and the number of turns at LUPREC.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn helix_defaults_follow_the_drawing_units() {
    let mut command = HelixCommand::new();
    command.base_radius = 6.0;
    command.height = 80.0;
    command.turns = 4.0;
    command.counter_clockwise = true;
    let cases = [
        (
            Step::Center,
            "HELIX  Number of turns = 4.00  Twist = CCW\nSpecify center point of base:",
        ),
        (
            Step::BaseRadius,
            "HELIX  Specify base radius or [Diameter] <6\">:",
        ),
        (Step::BaseDiameter, "HELIX  Specify base diameter <1'-0\">:"),
        (
            Step::TopRadius,
            "HELIX  Specify top radius or [Diameter] <6\">:",
        ),
        (Step::TopDiameter, "HELIX  Specify top diameter <1'-0\">:"),
        (
            Step::Final,
            "HELIX  Specify helix height or [Axis endpoint/Turns/turn Height/tWist] <6'-8\">:",
        ),
        (Step::Turns, "HELIX  Enter number of turns <4.00>:"),
        (
            Step::TurnHeight,
            "HELIX  Specify distance between turns <1'-8\">:",
        ),
    ];
    for (step, expected) in cases {
        command.step = step;
        assert_eq!(in_drawing_units(|| command.prompt()), expected);
    }
}
