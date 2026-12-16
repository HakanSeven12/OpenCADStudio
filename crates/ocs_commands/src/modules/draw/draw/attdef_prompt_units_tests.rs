//! The ATTDEF prompt defaults follow the drawing's units: the text height
//! in LUNITS, the rotation in AUNITS from ANGBASE, and the line spacing
//! factor at LUPREC.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn attdef_defaults_follow_the_drawing_units() {
    let mut command = AttdefCommand::new("ATTDEF", 0, "Standard".into(), 4.5, 1.0, 0.0, vec![]);
    command.spec.rotation = 90f64.to_radians();
    command.spec.line_spacing = 1.5;
    let cases = [
        (Step::Height, "Specify height <4 1/2\">:"),
        (Step::MHeight, "Specify height <4 1/2\">:"),
        (Step::Rotation, "Specify rotation angle of text <90d>:"),
        (Step::MRotation, "Specify rotation angle <90d>:"),
        (
            Step::MSpacing,
            "Enter line spacing factor or distance <1.50x>:",
        ),
    ];
    for (step, expected) in cases {
        command.step = step;
        assert_eq!(in_drawing_units(|| command.prompt()), expected);
    }
}

#[test]
fn attdef_rotation_counts_from_angbase() {
    let mut command = AttdefCommand::new("ATTDEF", 0, "Standard".into(), 4.5, 1.0, 0.0, vec![]);
    command.spec.rotation = 90f64.to_radians();
    command.step = Step::Rotation;
    assert_eq!(
        crate::modules::prompt_units_test_support::with_angbase_90(|| command.prompt()),
        "Specify rotation angle of text <0d>:"
    );
}

#[test]
fn attdef_status_height_follows_lunits() {
    let command = AttdefCommand::new("ATTDEF", 0, "Standard".into(), 4.5, 1.0, 0.0, vec![]);
    let text = in_drawing_units(|| command.status());
    assert!(text.contains("Text height:  4 1/2\"  Justify"), "{text}");
}
