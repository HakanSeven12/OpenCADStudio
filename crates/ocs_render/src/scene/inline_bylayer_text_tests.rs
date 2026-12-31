//! Inline colours of text drawn by the scene: a `\C256;` (ByLayer) run takes
//! its entity's layer colour, and on layer 0 inside a block the colour of the
//! layer the block reference is on, as layer 0's ByLayer colours do.

use document::entities::attribute_definition::MTextFlag;
use document::entities::{
    AttributeEntity, Insert, LeaderContentType, MText, MultiLeader, MultiLeaderPathType, Table,
};
use document::tables::{BlockRecord, Layer};
use document::types::{Color, Vector3};
use document::{Document, EntityType, Handle};

use crate::display::tess_util::aci_to_rgba;
use crate::scene::Scene;

const TEXT: &str = r"{\C256;BYLAYER} TEXT";

/// A document with layer ROJO in red and a block `B`.
fn document_with_red_layer() -> (Document, Handle) {
    let mut document = Document::new();
    let mut red = Layer::new("ROJO");
    red.color = Color::Index(1);
    document.layers.add(red).unwrap();
    let mut block = BlockRecord::new("B");
    block.handle = document.allocate_handle();
    let owner = block.handle;
    document.block_records.add(block).unwrap();
    (document, owner)
}

fn add_reference_on_red(document: &mut Document, attributes: Vec<AttributeEntity>) {
    let mut insert = Insert::new("B", Vector3::new(100.0, 0.0, 0.0));
    insert.common.layer = "ROJO".to_string();
    insert.attributes = attributes;
    document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
}

/// The colours of every glyph the scene draws.
fn glyph_colours(document: Document) -> Vec<[f32; 3]> {
    let mut scene = Scene::new();
    scene.session.document = document;
    scene
        .entity_wires()
        .iter()
        .flat_map(|wire| wire.text_verts.iter())
        .map(|vertex| [vertex.color[0], vertex.color[1], vertex.color[2]])
        .collect()
}

fn rgb(color: Color) -> [f32; 3] {
    let [r, g, b, _] = aci_to_rgba(&color);
    [r, g, b]
}

fn assert_bylayer_run_in_red(colours: &[[f32; 3]]) {
    let red = rgb(Color::Index(1));
    let cyan = rgb(Color::Index(4));
    assert!(
        colours.contains(&red),
        "no glyph in the reference layer's red: {colours:?}"
    );
    assert!(
        colours.contains(&cyan),
        "the rest of the text keeps its own cyan: {colours:?}"
    );
}

#[test]
fn layer_zero_mtext_in_a_block_draws_its_bylayer_run_in_the_reference_layer_colour() {
    let (mut document, owner) = document_with_red_layer();
    let mut text = MText::with_value(TEXT, Vector3::new(0.0, 0.0, 0.0));
    text.height = 2.5;
    text.common.layer = "0".to_string();
    text.common.color = Color::Index(4);
    text.common.owner_handle = owner;
    document
        .add_entity(EntityType::MText(Box::new(text)))
        .unwrap();
    add_reference_on_red(&mut document, Vec::new());

    assert_bylayer_run_in_red(&glyph_colours(document));
}

#[test]
fn layer_zero_mleader_in_a_block_draws_its_bylayer_run_in_the_reference_layer_colour() {
    let (mut document, owner) = document_with_red_layer();
    let mut leader = MultiLeader {
        content_type: LeaderContentType::MText,
        ..MultiLeader::default()
    };
    leader.context.text_string = TEXT.to_string();
    leader.context.text_height = 2.5;
    leader.path_type = MultiLeaderPathType::StraightLineSegments;
    leader.text_color = Color::Index(4);
    leader.context.text_color = Color::Index(4);
    leader.common.layer = "0".to_string();
    leader.common.owner_handle = owner;
    document
        .add_entity(EntityType::MultiLeader(Box::new(leader)))
        .unwrap();
    add_reference_on_red(&mut document, Vec::new());

    assert_bylayer_run_in_red(&glyph_colours(document));
}

#[test]
fn layer_zero_attribute_draws_its_bylayer_run_in_the_reference_layer_colour() {
    let (mut document, _) = document_with_red_layer();
    let mut attribute = AttributeEntity::new("NOTA".into(), TEXT.into());
    attribute.height = 2.5;
    attribute.mtext_flag = MTextFlag::MultiLine;
    attribute.is_multiline = true;
    attribute.common.layer = "0".to_string();
    attribute.common.color = Color::Index(4);
    add_reference_on_red(&mut document, vec![attribute]);

    assert_bylayer_run_in_red(&glyph_colours(document));
}

/// A cyan one-cell table on layer ROJO whose cell text is `value`.
fn table_on_red_layer(value: &str) -> Document {
    let (mut document, _) = document_with_red_layer();
    let mut table = Table::new(Vector3::new(0.0, 0.0, 0.0), 1, 1);
    table.set_cell_text(0, 0, value);
    table.columns[0].width = 60.0;
    table.rows[0].height = 8.0;
    table.common.layer = "ROJO".to_string();
    table.common.color = Color::Index(4);
    document
        .add_entity(EntityType::Table(Box::new(table)))
        .unwrap();
    document
}

#[test]
fn table_cell_draws_its_bylayer_run_in_the_table_layer_colour() {
    assert_bylayer_run_in_red(&glyph_colours(table_on_red_layer(TEXT)));
}

#[test]
fn table_cell_draws_an_inline_colour_run_in_that_colour() {
    let colours = glyph_colours(table_on_red_layer(r"{\C3;GREEN} TEXT"));
    let green = rgb(Color::Index(3));
    assert!(
        colours.contains(&green),
        "no glyph in the run's green: {colours:?}"
    );
    assert!(
        colours.contains(&rgb(Color::Index(4))),
        "the rest of the cell keeps the table's cyan: {colours:?}"
    );
}
