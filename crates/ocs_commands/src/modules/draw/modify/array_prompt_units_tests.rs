//! The ARRAY prompt defaults follow the drawing's units: spacings in LUNITS
//! and the polar fill angle in AUNITS.

use super::*;
use crate::modules::prompt_units_test_support::in_drawing_units;

#[test]
fn arrayrect_spacings_follow_lunits() {
    let mut command = ArrayRectCommand::new(vec![], vec![]);
    command.default_row_sp = 18.0;
    command.default_col_sp = 30.0;
    command.step = RectStep::RowSp { rows: 2, cols: 3 };
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "ARRAYRECT  Row spacing <1'-6\">  [2×3]:"
    );
    command.step = RectStep::ColSp {
        rows: 2,
        cols: 3,
        row_sp: 12.0,
    };
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "ARRAYRECT  Column spacing <2'-6\">  [2×3, row=1'-0\"]:"
    );
}

#[test]
fn arraypolar_fill_angle_follows_aunits() {
    let mut command = ArrayPolarCommand::new(vec![], vec![]);
    command.default_angle = 180.0;
    command.step = PolarStep::Angle {
        center: DVec3::ZERO,
        count: 6,
    };
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "ARRAYPOLAR  Enter total angle in degrees <180d>  [6 items]:"
    );
}

#[test]
fn arraypath_spacing_keeps_zero_inches() {
    let mut command = ArrayPathCommand::new(vec![], vec![], vec![]);
    command.default_spacing = 12.0;
    command.step = PathStep::Spacing {
        path_entity: EntityType::Line(Default::default()),
    };
    assert_eq!(
        in_drawing_units(|| command.prompt()),
        "ARRAYPATH  Enter distance between items along path <1'-0\">:"
    );
}
