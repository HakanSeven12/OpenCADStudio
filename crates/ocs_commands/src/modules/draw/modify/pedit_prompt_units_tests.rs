//! The PEDIT fuzz distance and segment width defaults follow LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn pedit_fuzz_and_widths_follow_lunits() {
    let mut command = PeditCommand::new(HashMap::default(), 0, 6, 6);
    command.join_fuzz = 18.0;
    command.mode = Mode::MultipleJoin;
    let text = in_drawing_units(|| command.prompt());
    assert!(text.ends_with("<1'-6\">:"), "{text}");
    command.mode = Mode::PolyWidthStart(0, 6.0);
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "PEDIT  Specify starting width for next segment <6\">:"
    );
    command.mode = Mode::PolyWidthEnd(0, 12.0);
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "PEDIT  Specify ending width for next segment <1'-0\">:"
    );
}
