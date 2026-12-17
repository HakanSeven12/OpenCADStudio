//! The SCALETEXT and TEXTALIGN defaults follow the drawing's units:
//! heights, lengths and spacing in LUNITS, the scale factor at LUPREC.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn scaletext_defaults_follow_the_drawing_units() {
    let mut command = ScaleTextCommand::new(Vec::new(), 4.5);
    command.default_height = 4.5;
    command.ref_length = 12.0;
    settings().scale_factor = 2.0;
    let cases = [
        (ScaleStep::Height, "<4 1/2\">"),
        (ScaleStep::Paper, "<4 1/2\">"),
        (ScaleStep::Factor, "<2.00>"),
        (ScaleStep::RefLength, "<1'-0\">"),
    ];
    for (step, expected) in cases {
        command.step = step;
        let text = plain(&in_drawing_units(|| command.prompt()));
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn textalign_spacing_follows_lunits() {
    let mut command = TextAlignCommand::new();
    settings().set_spacing = 18.0;
    command.step = AlignStep::SetSpacing;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<1'-6\">"), "{text}");
}

#[test]
fn textalign_spacing_readout_follows_lunits() {
    let text = plain(&in_drawing_units(|| spacing_label(Spacing::Set, 18.0)));
    assert!(text.contains("1'-6\""), "{text}");
}
