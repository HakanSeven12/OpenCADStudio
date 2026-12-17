//! The MTEXT defaults follow the drawing's units: heights and widths in
//! LUNITS, the rotation in AUNITS and the line spacing factor at LUPREC.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn mtext_defaults_follow_the_drawing_units() {
    let mut command = MTextCommand::with_defaults(4.5, "Standard".into());
    command.rotation = 90f64.to_radians();
    command.line_spacing = 1.5;
    let cases = [
        (Step::Height, "<4 1/2\">"),
        (Step::Rotation, "<90d>"),
        (Step::LineSpacing, "<1.50x>"),
    ];
    for (step, expected) in cases {
        command.step = step;
        let text = plain(&in_drawing_units(|| command.prompt()));
        assert!(text.contains(expected), "{text}");
    }
    for step in [
        Step::TotalWidth,
        Step::ColumnWidth,
        Step::ColumnGutter,
        Step::ColumnHeight,
    ] {
        let expected = in_drawing_units(|| {
            crate::entities::prompt_values::length(command.column_default(step))
        });
        command.step = step;
        let text = plain(&in_drawing_units(|| command.prompt()));
        assert!(text.contains(&format!("<{expected}>")), "{text}");
        assert!(text.contains('"'), "{text}");
    }
}

#[test]
fn mtext_rotation_counts_from_angbase() {
    let mut command = MTextCommand::with_defaults(4.5, "Standard".into());
    command.rotation = 90f64.to_radians();
    command.step = Step::Rotation;
    let text = plain(&crate::modules::prompt_units_test_support::with_angbase_90(
        || command.prompt(),
    ));
    assert!(text.contains("<0d>"), "{text}");
}

#[test]
fn mtext_header_height_follows_lunits() {
    let mut command = MTextCommand::with_defaults(4.5, "Standard".into());
    command.step = Step::FirstCorner;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("Text height:  4 1/2\"  "), "{text}");
}
