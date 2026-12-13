//! The BASE and INSBASE point defaults follow LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn base_point_default_follows_lunits() {
    let point = DVec3::new(18.0, 6.0, 0.0);
    let command = BaseCommand::new(point);
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "Enter base point <1'-6\",6\",0\">:"
    );
    let command = BaseCommand::insbase(point);
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<1'-6\",6\",0\">"), "{text}");
}
