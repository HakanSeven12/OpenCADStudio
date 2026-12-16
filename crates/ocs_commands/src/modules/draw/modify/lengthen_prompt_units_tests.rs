//! The LENGTHEN defaults follow the drawing's units: lengths in LUNITS,
//! angles in AUNITS and the percentage at LUPREC.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn lengthen_defaults_follow_the_drawing_units() {
    LENGTHEN_DEFAULTS.with(|value| {
        let mut defaults = value.lock().unwrap_or_else(|e| e.into_inner());
        defaults.delta = 6.0;
        defaults.total = 18.0;
        defaults.percent = 150.0;
        defaults.delta_angle = 45.0;
        defaults.total_angle = 90.0;
    });
    let mut command = LengthenCommand::new();
    let cases = [
        (ValueMode::Delta, "LENGTHEN  Enter delta length <6\">:"),
        (ValueMode::Total, "LENGTHEN  Enter total length <1'-6\">:"),
        (
            ValueMode::Percent,
            "LENGTHEN  Enter percentage length <150.00>:",
        ),
        (ValueMode::DeltaAngle, "LENGTHEN  Enter delta angle <45d>:"),
        (ValueMode::TotalAngle, "LENGTHEN  Enter total angle <90d>:"),
    ];
    for (mode, expected) in cases {
        command.state = LenState::Value(mode);
        assert_eq!(in_drawing_units(|| command.prompt()), expected);
    }
}

#[test]
fn lengthen_measured_length_follows_lunits() {
    let mut command = LengthenCommand::new();
    command.measurement = Some(18.0);
    let text = in_drawing_units(|| command.prompt());
    assert!(text.starts_with("Length: 1'-6\"  LENGTHEN  "), "{text}");
}
