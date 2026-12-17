//! The TEXT height and rotation defaults follow the drawing's units: the
//! height in LUNITS, the rotation in AUNITS from ANGBASE.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn text_height_and_rotation_follow_the_drawing_units() {
    let defaults = TextCreationDefaults {
        style_name: "Standard".into(),
        height: 4.5,
        width_factor: 1.0,
        oblique_angle: 0.0,
    };
    let mut command = TextCommand::with_defaults(defaults, Vec::new(), 1.0, 0);
    command.height = 4.5;
    command.rotation = 90f64.to_radians();
    command.annotative = false;
    command.step = Step::Height;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<4 1/2\">"), "{text}");
    command.annotative = true;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<4 1/2\">"), "{text}");
    command.step = Step::Rotation;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<90d>"), "{text}");
}

#[test]
fn text_rotation_counts_from_angbase() {
    let defaults = TextCreationDefaults {
        style_name: "Standard".into(),
        height: 4.5,
        width_factor: 1.0,
        oblique_angle: 0.0,
    };
    let mut command = TextCommand::with_defaults(defaults, Vec::new(), 1.0, 0);
    command.rotation = 90f64.to_radians();
    command.step = Step::Rotation;
    let text = plain(&crate::modules::prompt_units_test_support::with_angbase_90(
        || command.prompt(),
    ));
    assert!(text.contains("<0d>"), "{text}");
}

#[test]
fn text_header_and_style_list_follow_the_drawing_units() {
    let defaults = TextCreationDefaults {
        style_name: "Standard".into(),
        height: 4.5,
        width_factor: 1.0,
        oblique_angle: 0.0,
    };
    let mut style = TextStyle::new("Standard");
    style.height = 18.0;
    style.width_factor = 1.5;
    style.oblique_angle = 15f64.to_radians();
    let mut command = TextCommand::with_defaults(defaults, vec![style], 1.0, 0);
    command.height = 4.5;
    command.justified = false;
    command.step = Step::Start;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("Text height:  4 1/2\"  "), "{text}");
    let text = in_drawing_units(|| command.style_listing("*"));
    assert!(
        text.contains("Height: 1'-6\"  Width factor: 1.50  Obliquing angle: 15d\n"),
        "{text}"
    );
}
