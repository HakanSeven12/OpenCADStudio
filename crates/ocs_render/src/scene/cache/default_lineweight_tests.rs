//! The Default lineweight is a width of its own, 0.25 mm: it is neither a
//! pixel nor the weight of the object's layer.

use std::collections::HashSet;

use document::entities::{Insert, Line};
use document::tables::{BlockRecord, Layer};
use document::types::{LineWeight, Vector3};
use document::{Document, EntityType};

const PX_PER_MM: f32 = 96.0 / 25.4;

/// A document whose layer WALLS has a 0.5 mm lineweight.
fn walls_document() -> Document {
    let mut document = Document::new();
    let mut layer = Layer::new("WALLS");
    layer.line_weight = LineWeight::Value(50);
    document.layers.add(layer).unwrap();
    document
}

fn line(layer: &str, weight: LineWeight) -> Line {
    let mut line = Line::from_points(Vector3::ZERO, Vector3::new(100.0, 0.0, 0.0));
    line.common.layer = layer.to_string();
    line.common.line_weight = weight;
    line
}

/// The one width `entity` draws with, in millimetres.
fn width(document: &Document, entity: EntityType) -> f32 {
    let wires = crate::scene::tessellate_entity(
        document,
        &HashSet::default(),
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        None,
        &entity,
        None,
        None,
        None,
        None,
        &HashSet::default(),
        Default::default(),
    );
    // Only the line itself, not what else a block reference may give.
    let drawn: Vec<f32> = wires
        .iter()
        .filter(|wire| wire.points.iter().any(|point| point[0] > 99.0))
        .map(|wire| wire.line_weight_px / PX_PER_MM)
        .collect();
    assert_eq!(drawn.len(), 1, "{:?}", wires.iter().map(|w| &w.points).collect::<Vec<_>>());
    drawn[0]
}

fn assert_width(what: &str, width: f32, expected: f32) {
    assert!((width - expected).abs() < 1e-4, "{what}: {width} mm, expected {expected} mm");
}

#[test]
fn a_default_lineweight_is_a_quarter_millimetre() {
    let document = walls_document();
    // Layer 0 has the Default lineweight itself.
    for weight in [LineWeight::ByLayer, LineWeight::Default, LineWeight::Value(25)] {
        let what = format!("layer 0, {weight:?}");
        assert_width(&what, width(&document, EntityType::Line(line("0", weight))), 0.25);
    }
}

#[test]
fn an_object_with_the_default_lineweight_leaves_the_layer_weight_alone() {
    let document = walls_document();
    assert_width("ByLayer", width(&document, EntityType::Line(line("WALLS", LineWeight::ByLayer))), 0.5);
    assert_width("Default", width(&document, EntityType::Line(line("WALLS", LineWeight::Default))), 0.25);
}

#[test]
fn a_layer_zero_child_with_the_default_lineweight_leaves_the_insert_layer_alone() {
    for (weight, expected) in [(LineWeight::ByLayer, 0.5), (LineWeight::Default, 0.25)] {
        let mut document = walls_document();
        let mut block = BlockRecord::new("B");
        block.handle = document.allocate_handle();
        let owner = block.handle;
        document.block_records.add(block).unwrap();
        let mut child = line("0", weight);
        child.common.owner_handle = owner;
        document.add_entity(EntityType::Line(child)).unwrap();
        let mut insert = Insert::new("B", Vector3::ZERO);
        insert.common.layer = "WALLS".to_string();
        let what = format!("{weight:?} child");
        assert_width(&what, width(&document, EntityType::Insert(Box::new(insert))), expected);
    }
}
