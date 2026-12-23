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

#[test]
fn minsert_asks_for_scale_and_rotation_before_the_rows() {
    let mut command =
        MinsertCommand::new_with_usage(vec!["B".to_string()], Default::default(), 0);
    command.on_text_input("B");
    command.on_point(DVec3::new(5.0, 6.0, 0.0));
    let mut last = None;
    for typed in ["2", "3", "90", "2", "4", "10", "20"] {
        last = command.on_text_input(typed);
    }
    let Some(CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::Insert(ins)))) = last else {
        panic!("no block reference")
    };
    assert!((ins.x_scale() - 2.0).abs() < 1e-12 && (ins.y_scale() - 3.0).abs() < 1e-12);
    assert!((ins.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert_eq!((ins.row_count, ins.column_count), (2, 4));
    assert_eq!((ins.row_spacing, ins.column_spacing), (10.0, 20.0));
}

#[test]
fn minsert_refuses_a_value_it_cannot_use_and_asks_again() {
    let mut command =
        MinsertCommand::new_with_usage(vec!["B".to_string()], Default::default(), 0);
    command.on_text_input("B");
    command.on_point(DVec3::ZERO);
    for (idx, typed) in [
        (ParamIdx::XScale, "0"),
        (ParamIdx::YScale, "wide"),
        (ParamIdx::Rotation, "up"),
        (ParamIdx::Rows, "0"),
        (ParamIdx::Columns, "2.5"),
        (ParamIdx::RowSpacing, "abc"),
    ] {
        command.step = Step::Params {
            name: "B".into(),
            point: Vector3::default(),
            idx,
        };
        let before = command.prompt();
        assert!(
            matches!(command.on_text_input(typed), Some(CmdResult::ReportError(_))),
            "{typed} at {before}"
        );
        assert_eq!(command.prompt(), before);
    }
}
