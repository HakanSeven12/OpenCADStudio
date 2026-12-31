use super::*;
use document::entities::EntityType;

/// A cell whose content format overrides the text height (0.3 against the
/// style's 0.11) hands that height, and its text style and colour, to the
/// cells a fill makes.
#[test]
fn a_fill_copies_the_content_format_overrides() {
    use document::entities::table::CellStylePropertyFlags as P;
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 2, 4);
    table.set_cell_text(0, 0, "5");
    {
        let content = &mut table.cell_mut(0, 0).unwrap().contents[0];
        content.text_height = 0.3;
        content.format_override_flags = P::TEXT_HEIGHT.bits() as i32;
        content.color = document::types::Color::from_index(1);
        content.alignment = 7;
    }
    let (origin, horizontal, down) = grip_frame(&table);
    let x: f64 = table.columns.iter().take(3).map(|c| c.width).sum::<f64>()
        + table.columns[3].width / 2.0;
    let point = origin + horizontal * x + down * (table.rows[0].height / 2.0);
    apply_cell_grip(&mut table, (0, 0, 0, 0), CELL_GRIP_FILL, point);
    for column in 1..4 {
        let row = &table.rows[0];
        let cell = table.cell(0, column).unwrap();
        let content = &cell.contents[0];
        assert_eq!(
            cell_text_height(&table, row, column, cell, content, Some(0.11)),
            Some(0.3),
            "column {column}"
        );
        assert_eq!(content.color, document::types::Color::from_index(1));
        assert_eq!(content.alignment, 7);
    }
}

/// A formula whose body holds a field (`(B1*%<\AcVar CustomDP.Name>%)/1000`,
/// as a saved drawing stores it) filled to the right moves its
/// cell references like any formula and keeps the field, each target
/// showing its own result.
#[test]
fn a_filled_formula_with_a_custom_property_field_moves_its_references() {
    let mut document = document::Document::new();
    document.summary_info.custom_properties = vec![("Panou_Putere".into(), "455".into())];
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 4);
    for (column, value) in ["100", "200", "300"].iter().enumerate() {
        table.set_cell_text(0, column + 1, value);
    }
    let centre = {
        let (origin, horizontal, down) = grip_frame(&table);
        let x: f64 = table.columns.iter().take(3).map(|c| c.width).sum::<f64>()
            + table.columns[3].width / 2.0;
        let y: f64 = table.rows[0].height + table.rows[1].height / 2.0;
        origin + horizontal * x + down * y
    };
    let handle = document
        .add_entity(EntityType::Table(Box::new(table)))
        .expect("table");
    document
        .set_table_cell_field(
            handle,
            1,
            1,
            r"%<\_FldIdx 0>%",
            vec![document::fields::NewField::new(
                r#"\AcExpr ((B1*%<\AcVar CustomDP.Panou_Putere>%)/1000) \f "%lu2%pr1""#,
                "45.5",
            )],
        )
        .expect("formula cell");
    set_prop_cell_range(Some((1, 1, 1, 1)));
    let pairs = apply_fill_grip(&mut document, handle, GripApply::Absolute(centre));
    set_prop_cell_range(None);
    let pairs = pairs.expect("fill pairs");
    assert!(commit_fill_fields(&mut document, handle, &pairs));
    let shown = |document: &document::Document, column: usize| {
        let Some(EntityType::Table(table)) = document.get_entity(handle) else {
            panic!("table");
        };
        shown_cell_text(document, table, 1, column)
    };
    assert_eq!(shown(&document, 1), "45.5");
    assert_eq!(shown(&document, 2), "91.0");
    assert_eq!(shown(&document, 3), "136.5");
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("table");
    };
    let code = |column: usize| {
        let content = &table.cell(1, column).unwrap().contents[0];
        let Some(document::objects::ObjectType::Field(container)) =
            document.objects.get(&content.field_handle?)
        else {
            return None;
        };
        let Some(document::objects::ObjectType::Field(child)) =
            document.objects.get(container.child_fields.first()?)
        else {
            return None;
        };
        Some(child.code.clone())
    };
    assert!(code(3).unwrap().starts_with(r"\AcExpr ((D1*"), "{:?}", code(3));
    // A source cell keeps its own references.
    assert!(code(1).unwrap().starts_with(r"\AcExpr ((B1*"), "{:?}", code(1));
    // The target follows the cell it refers to.
    let Some(EntityType::Table(table)) = document.get_entity_mut(handle) else {
        panic!("table");
    };
    table.set_cell_text(0, 3, "1000");
    assert_eq!(shown(&document, 3), "455.0");
}

/// A formula cell drawn at its own 0.3 height (against the row style's
/// 0.11), a decimal number, fills to the right: once each filled formula
/// is a formula field again, it still has the source's height, number
/// format and data type.
#[test]
fn a_filled_formula_keeps_the_source_cells_format_after_it_becomes_a_field() {
    use document::entities::table::{CellStylePropertyFlags as P, CellValueType};
    let mut document = document::Document::new();
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 4);
    for (column, value) in ["100", "200", "300"].iter().enumerate() {
        table.set_cell_text(0, column + 1, value);
    }
    let centre = {
        let (origin, horizontal, down) = grip_frame(&table);
        let x: f64 = table.columns.iter().take(3).map(|c| c.width).sum::<f64>()
            + table.columns[3].width / 2.0;
        let y: f64 = table.rows[0].height + table.rows[1].height / 2.0;
        origin + horizontal * x + down * y
    };
    let handle = document
        .add_entity(EntityType::Table(Box::new(table)))
        .expect("table");
    document
        .set_table_cell_field(
            handle,
            1,
            1,
            r"%<\_FldIdx 0>%",
            vec![document::fields::NewField::new(
                r#"\AcExpr (B1*455/1000) \f "%lu2%pr3""#,
                "45.500",
            )],
        )
        .expect("formula cell");
    {
        let Some(EntityType::Table(table)) = document.get_entity_mut(handle) else {
            panic!("table");
        };
        let content = &mut table.cell_mut(1, 1).unwrap().contents[0];
        content.text_height = 0.3;
        content.format_override_flags = P::TEXT_HEIGHT.bits() as i32;
        content.value.value_type = CellValueType::Double;
        content.value.numeric_value = 45.5;
    }
    set_prop_cell_range(Some((1, 1, 1, 1)));
    let pairs = apply_fill_grip(&mut document, handle, GripApply::Absolute(centre));
    set_prop_cell_range(None);
    assert!(commit_fill_fields(
        &mut document,
        handle,
        &pairs.expect("fill pairs")
    ));
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("table");
    };
    assert_eq!(shown_cell_text(&document, table, 1, 2), "91.000");
    for column in 2..4 {
        let row = &table.rows[1];
        let cell = table.cell(1, column).unwrap();
        let content = &cell.contents[0];
        assert!(
            content.field_handle.is_some(),
            "column {column} is a formula field"
        );
        assert_eq!(
            cell_text_height(table, row, column, cell, content, Some(0.11)),
            Some(0.3),
            "column {column} height"
        );
        assert_eq!(
            content.value.value_type,
            CellValueType::Double,
            "column {column} type"
        );
        assert_eq!(
            cell_value_picture(row, column, table, cell),
            cell_value_picture(row, 1, table, table.cell(1, 1).unwrap()),
            "column {column} format"
        );
    }
}
