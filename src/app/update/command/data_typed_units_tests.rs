//! Insert Table and the scale list read typed values as what they are:
//! counts, a length and factors.

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::TableMsg;
use crate::ui::window::annotation_data::TableInsertField;

/// A new millimetre drawing, with this thread's unit context seeded from it.
fn millimetres() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    let _ = app.update(Message::CommandInput(String::new()));
    app
}

#[test]
fn insert_table_reads_counts_and_a_column_width() {
    let mut app = millimetres();
    let field = |app: &mut OpenCADStudio, value: TableInsertField| {
        let _ = app.update(Message::Table(TableMsg::InsertField(value)));
    };
    field(&mut app, TableInsertField::Columns("=2*3".into()));
    field(&mut app, TableInsertField::ColumnWidth("2cm".into()));
    field(&mut app, TableInsertField::DataRows("4".into()));
    field(&mut app, TableInsertField::RowHeight("=1+1".into()));
    let _ = app.update(Message::Table(TableMsg::InsertApply));
    let saved = app.prefs.table_insert;
    assert_eq!(saved.columns, 6);
    assert!(
        (saved.column_width - 20.0).abs() < 1e-9,
        "{}",
        saved.column_width
    );
    assert_eq!(saved.row_lines, 2);
}

#[test]
fn a_scale_side_is_a_factor() {
    use super::super::styles::scale_number;
    assert_eq!(scale_number("=1/4"), Some(0.25));
    assert_eq!(scale_number("50"), Some(50.0));
    assert_eq!(scale_number("2m"), None);
}
