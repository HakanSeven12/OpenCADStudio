//! The PLINE width defaults follow LUNITS and keep zero inches, like every
//! other prompt default.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn pline_width_defaults_follow_lunits() {
    let command = PlineCommand::new();
    assert_eq!(
        in_drawing_units(|| command.width_prompt(false, false, 12.0)),
        "PLINE  Specify starting width <1'-0\">:"
    );
    assert_eq!(
        in_drawing_units(|| command.width_prompt(true, true, 12.0)),
        "PLINE  Specify ending half-width <6\">:"
    );
}

#[test]
fn pline_width_option_label_follows_lunits() {
    let mut command = PlineCommand::new();
    command.cur_width = (12.0, 12.0);
    command.vertices.push(Default::default());
    command.sub = Sub::WidthStart { half: false };
    let options = in_drawing_units(|| {
        let labels: Vec<String> = command.options().into_iter().map(|o| o.label).collect();
        labels.join(" ")
    });
    assert_eq!(options, "<1'-0\">");
}
