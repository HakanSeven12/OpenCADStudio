use super::*;
use document::entities::attribute_definition::MTextFlag;
use document::entities::{AttributeDefinition, Insert, MText};
use document::tables::BlockRecord;

/// Lowest and highest point of the letters block `B` draws for `definition`.
fn drawn(mut definition: AttributeDefinition) -> [f32; 2] {
    let mut document = Document::new();
    let mut block = BlockRecord::new("B");
    block.handle = document.allocate_handle();
    definition.common.owner_handle = block.handle;
    document.block_records.add(block).unwrap();
    document.add_entity(EntityType::AttributeDefinition(Box::new(definition))).unwrap();
    let insert = Insert::new("B", Vector3::ZERO);
    document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    let cache = BlockCache::build(
        &document,
        BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default()),
    );
    let members = &cache.defn("B").expect("the block").subs;
    let wires = members.iter().filter_map(|member| match member {
        LocalSub::Wire(wire) => Some(wire),
        _ => None,
    });
    let letters = wires.flat_map(|wire| &wire.details().text_verts);
    letters.fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], vertex| {
        [low.min(vertex.pos[1]), high.max(vertex.pos[1])]
    })
}

fn constant(value: &str) -> AttributeDefinition {
    let mut definition = AttributeDefinition::new("NOTE".into(), String::new(), value.into());
    definition.height = 2.5;
    definition.flags.constant = true;
    definition
}

#[test]
fn a_constant_attribute_draws_the_lines_of_its_value() {
    let [low, high] = drawn(constant("ONE"));
    assert!((2.0..4.0).contains(&(high - low)), "one line: {low} to {high}");

    let mut definition = constant("ONE\\PTWO");
    definition.is_multiline = true;
    definition.mtext_flag = MTextFlag::ConstantMultiLine;
    let mut text = MText::with_value("ONE\\PTWO", Vector3::ZERO);
    text.height = 2.5;
    definition.embedded_mtext = Some(Box::new(text));
    // Hung from its top corner, the second line 25/6 under the first.
    let [low, high] = drawn(definition);
    assert!(high < 1.0 && (-8.5..-6.0).contains(&low), "two lines: {low} to {high}");
}
