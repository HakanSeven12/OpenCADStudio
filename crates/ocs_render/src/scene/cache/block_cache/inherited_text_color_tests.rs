use super::*;
use document::entities::{Insert, MText, Text};
use document::tables::BlockRecord;

/// The glyph colours of `text` in a block placed in green, on `background`.
fn glyph_colors(mut text: EntityType, background: [f32; 4]) -> Vec<[f32; 3]> {
    let mut document = Document::new();
    let mut block = BlockRecord::new("NOTE");
    block.handle = document.allocate_handle();
    text.common_mut().owner_handle = block.handle;
    document.block_records.add(block).unwrap();
    document.add_entity(text).unwrap();
    let mut insert = Insert::new("NOTE", Vector3::new(100.0, 0.0, 0.0));
    insert.common.color = AcadColor::Index(3);
    let handle = document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    let cache = BlockCache::build(
        &document,
        BlockBuild { bg_color: background, ..BlockBuild::new(&Default::default()) },
    );
    let wires = crate::scene::convert::tess::tessellate_entity(
        &document,
        &Default::default(),
        None,
        background,
        1.0,
        None,
        document.get_entity(handle).unwrap(),
        Some(&cache),
        None,
        None,
        None,
        &Default::default(),
        Default::default(),
    );
    let mut colors: Vec<[f32; 3]> = wires
        .iter()
        .flat_map(|wire| wire.text_verts.iter())
        .map(|vertex| [vertex.color[0], vertex.color[1], vertex.color[2]])
        .collect();
    colors.dedup();
    assert!(!colors.is_empty(), "the text draws glyphs");
    colors
}

fn mtext(value: &str, color: AcadColor) -> EntityType {
    let mut text = MText::with_value(value, Vector3::new(0.0, 0.0, 0.0));
    text.common.color = color;
    EntityType::MText(Box::new(text))
}

const PAPER: [f32; 4] = [1.0; 4];
const SCREEN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 3] = [0.0, 1.0, 0.0];

/// Text ByBlock takes the insert's colour on white paper as on a dark
/// screen; it was drawn black there.
#[test]
fn byblock_text_follows_the_insert_on_white_paper() {
    for background in [SCREEN, PAPER] {
        assert_eq!(
            glyph_colors(mtext("12.05", AcadColor::ByBlock), background),
            [GREEN],
            "on {background:?}",
        );
        let mut text = Text::with_value("60", Vector3::new(0.0, 0.0, 0.0));
        text.common.color = AcadColor::ByBlock;
        assert_eq!(glyph_colors(EntityType::Text(Box::new(text)), background), [GREEN]);
    }
}

/// Colours of its own stay, and colour 7 still turns with the background.
#[test]
fn text_with_its_own_color_keeps_it_on_white_paper() {
    let red = [1.0, 0.0, 0.0];
    assert_eq!(glyph_colors(mtext("a", AcadColor::Index(1)), PAPER), [red]);
    assert_eq!(glyph_colors(mtext("a{\\C1;b}", AcadColor::ByBlock), PAPER), [GREEN, red]);
    assert_eq!(glyph_colors(mtext("a", AcadColor::Index(7)), PAPER), [[0.0; 3]]);
    assert_eq!(glyph_colors(mtext("a", AcadColor::Index(7)), SCREEN), [[1.0; 3]]);
}
