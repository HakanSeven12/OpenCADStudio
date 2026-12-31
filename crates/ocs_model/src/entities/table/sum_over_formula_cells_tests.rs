use super::*;
use document::entities::EntityType;

/// Row 0 holds the source number; row 1 holds `count` formula cells
/// (`formula` is the AcExpr body; column `skip` stays empty); row 2 holds
/// the Sum over the formula row. Returns what the Sum cell shows.
fn shown_total(formula: &str, property: Option<&str>, skip: Option<usize>) -> String {
    let mut document = document::Document::new();
    if let Some(value) = property {
        document.summary_info.custom_properties = vec![("Panou_Putere".into(), value.into())];
    }
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 4);
    table.set_cell_text(0, 0, "100");
    let handle = document
        .add_entity(EntityType::Table(Box::new(table)))
        .expect("table");
    for column in 0..4 {
        if skip == Some(column) {
            continue;
        }
        document
            .set_table_cell_field(
                handle,
                1,
                column,
                r"%<\_FldIdx 0>%",
                vec![document::fields::NewField::new(
                    format!(r"\AcExpr ({formula})"),
                    "",
                )],
            )
            .expect("formula cell");
    }
    document
        .set_table_cell_field(
            handle,
            2,
            0,
            r"%<\_FldIdx 0>%",
            vec![document::fields::NewField::new(
                r"\AcExpr (Sum(A2:D2))",
                "",
            )],
        )
        .expect("total cell");
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("table");
    };
    shown_cell_text(&document, table, 2, 0)
}

#[test]
fn sum_over_formula_cells_gives_the_sum() {
    assert_eq!(shown_total("A1*2", None, None), "800");
}

#[test]
fn sum_over_formula_cells_skips_an_empty_cell() {
    assert_eq!(shown_total("A1*2", None, Some(2)), "600");
}

#[test]
fn sum_over_formula_cells_with_a_custom_property_field() {
    assert_eq!(
        shown_total(r"(A1*%<\AcVar CustomDP.Panou_Putere>%)/1000", Some("455"), None),
        "182"
    );
    assert_eq!(
        shown_total(r"(A1*%<\AcVar CustomDP.Panou_Putere>%)/1000", Some("455"), Some(1)),
        "136.5"
    );
}

/// The total keeps the number format its formula carries after the
/// expression (`\f "%lu2%pr2"`), over cells that carry one too.
#[test]
fn sum_over_formula_cells_keeps_its_number_format() {
    let mut document = document::Document::new();
    document.summary_info.custom_properties = vec![("Panou_Putere".into(), "455".into())];
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 4);
    table.set_cell_text(0, 0, "100");
    let handle = document
        .add_entity(EntityType::Table(Box::new(table)))
        .expect("table");
    for column in 0..4 {
        document
            .set_table_cell_field(
                handle,
                1,
                column,
                r"%<\_FldIdx 0>%",
                vec![document::fields::NewField::new(
                    r#"\AcExpr ((A1*%<\AcVar CustomDP.Panou_Putere>%)/1000) \f "%lu2%pr1""#,
                    "",
                )],
            )
            .expect("formula cell");
    }
    document
        .set_table_cell_field(
            handle,
            2,
            0,
            r"%<\_FldIdx 0>%",
            vec![document::fields::NewField::new(
                r#"\AcExpr (Sum(A2:D2)) \f "%lu2%pr2""#,
                "",
            )],
        )
        .expect("total cell");
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("table");
    };
    assert_eq!(shown_cell_text(&document, table, 1, 0), "45.5");
    assert_eq!(shown_cell_text(&document, table, 2, 0), "182.00");
}
