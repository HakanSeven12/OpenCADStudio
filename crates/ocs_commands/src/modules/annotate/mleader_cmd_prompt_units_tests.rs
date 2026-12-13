//! The MLEADER landing distance follows LUNITS and the angle constraints
//! follow AUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn mleader_defaults_follow_the_drawing_units() {
    let mut command = MLeaderCommand::new();
    command.landing_length = 6.0;
    command.first_angle = Some(45f64.to_radians());
    command.second_angle = None;
    let cases = [
        (Step::LandingLength, "<6\">"),
        (Step::FirstAngle, "<45d>"),
        (Step::SecondAngle, "<0d>"),
    ];
    for (step, expected) in cases {
        command.step = step;
        let text = plain(&in_drawing_units(|| command.prompt()));
        assert!(text.contains(expected), "{text}");
    }
}
