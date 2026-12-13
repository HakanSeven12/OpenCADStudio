//! The point cloud section length and tolerance defaults follow LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn section_lengths_follow_lunits() {
    let saved = settings();
    set_settings(Settings {
        min_length: 18.0,
        connect: 6.0,
        ..saved.clone()
    });
    let mut command = SectionCommand::new(false, Clouds(Vec::new()), Vec::new());
    command.step = SectionStep::MinLength;
    let min_length = in_drawing_units(|| command.setting_prompt());
    command.step = SectionStep::Connect;
    let connect = in_drawing_units(|| command.setting_prompt());
    set_settings(saved);
    assert_eq!(min_length, "Minimum line length <1'-6\">:");
    assert_eq!(connect, "Connect lines tolerance <6\">:");
}
