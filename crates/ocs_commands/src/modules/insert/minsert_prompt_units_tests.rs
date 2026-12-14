//! The MINSERT row and column spacing defaults follow LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn minsert_spacings_follow_lunits() {
    let mut command = MinsertCommand::new_with_usage(Vec::new(), Default::default(), 0);
    command.row_spacing = 18.0;
    command.column_spacing = 30.0;
    let params = |idx| Step::Params {
        name: "B".into(),
        point: Vector3::default(),
        idx,
    };
    command.step = params(ParamIdx::RowSpacing);
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<1'-6\">"), "{text}");
    command.step = params(ParamIdx::ColumnSpacing);
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("<2'-6\">"), "{text}");
}
