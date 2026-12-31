use super::*;
use document::entities::table::{CellContent, CellType};
use document::entities::{Arc, Block, BlockEnd, EntityType, Insert, Line};
use document::tables::BlockRecord;
use document::types::Vector3;
use document::Document;

fn define(doc: &mut Document, name: &str, members: Vec<EntityType>) -> document::Handle {
    let owner = doc.allocate_handle();
    let mut record = BlockRecord::new(name);
    record.handle = owner;
    doc.block_records.add(record).unwrap();
    let mut block = Block::new(name, Vector3::ZERO);
    block.common.owner_handle = owner;
    let mut end = BlockEnd::new();
    end.common.owner_handle = owner;
    let mut all = vec![EntityType::Block(Box::new(block))];
    all.extend(members);
    all.push(EntityType::BlockEnd(end));
    for mut entity in all {
        entity.common_mut().owner_handle = owner;
        doc.add_entity(entity).unwrap();
    }
    owner
}

/// The box of the block as drawn in the only cell (0..40 by -20..0).
fn drawn(doc: &Document, block: document::Handle) -> document::types::BoundingBox3D {
    let mut table = Table::new(Vector3::ZERO, 1, 1);
    table.set_column_width(0, 40.0);
    table.set_row_height(0, 20.0);
    let cell = table.cell_mut(0, 0).unwrap();
    cell.contents = vec![CellContent::block(block)];
    cell.cell_type = CellType::Block;
    cell.auto_fit = true;
    let inserts = block_cell_inserts(&table, doc, 1.0);
    assert_eq!(inserts.len(), 1);
    crate::entities::bounds::insert_world_bounds(doc, &inserts[0]).unwrap()
}

/// Fills the height between the margins and sits in the middle.
fn assert_fits(name: &str, b: document::types::BoundingBox3D) {
    let height = b.max.y - b.min.y;
    assert!(height > 10.0 && height <= 20.0, "{name}: {b:?}");
    assert!((b.min.x + b.max.x - 40.0).abs() < 1e-3, "{name}: {b:?}");
    assert!((b.min.y + b.max.y + 20.0).abs() < 1e-3, "{name}: {b:?}");
}

#[test]
fn a_block_of_an_arc_or_of_blocks_fits_its_cell() {
    let mut doc = Document::new();
    let mut arc = Arc::new();
    arc.center = Vector3::new(100.0, 50.0, 0.0);
    arc.radius = 10.0;
    arc.start_angle = 0.0;
    arc.end_angle = std::f64::consts::FRAC_PI_2;
    let quarter = define(&mut doc, "QUARTER", vec![EntityType::Arc(arc)]);
    assert_fits("arc", drawn(&doc, quarter));

    let mut line = Line::new();
    line.end = Vector3::new(3.0, 3.0, 0.0);
    define(&mut doc, "INNER", vec![EntityType::Line(line)]);
    let inner = Insert::new("INNER", Vector3::new(7.0, 7.0, 0.0));
    let outer = define(&mut doc, "OUTER", vec![EntityType::Insert(Box::new(inner))]);
    assert_fits("nested", drawn(&doc, outer));
}
