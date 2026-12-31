use super::*;
use document::entities::{Insert, UnknownEntity};
use document::tables::BlockRecord;

/// A preview of `records` as `(type, data)`.
fn preview(records: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (kind, data) in records {
        body.extend_from_slice(&(8 + data.len() as u32).to_le_bytes());
        body.extend_from_slice(&kind.to_le_bytes());
        body.extend_from_slice(data);
    }
    let mut blob = (8 + body.len() as u32).to_le_bytes().to_vec();
    blob.extend_from_slice(&(records.len() as u32).to_le_bytes());
    blob.extend(body);
    blob
}

fn word(value: u32) -> Vec<u8> {
    value.to_le_bytes().to_vec()
}

fn points(points: &[[f64; 2]]) -> Vec<u8> {
    let mut data = word(points.len() as u32);
    for [x, y] in points {
        for value in [*x, *y, 0.0] {
            data.extend_from_slice(&value.to_le_bytes());
        }
    }
    data
}

/// What a block holding one application object with `records` draws, seen
/// through an insert at (100, 0) with the colour green.
fn drawn(records: &[(u32, Vec<u8>)], invisible: bool) -> Vec<WireModel> {
    placed(records, invisible, 1.0, 0.0)
}

/// As [`drawn`], with the insert scaled by `scale` and turned by `angle`.
fn placed(
    records: &[(u32, Vec<u8>)],
    invisible: bool,
    scale: f64,
    angle: f64,
) -> Vec<WireModel> {
    let mut document = Document::new();
    let mut block = BlockRecord::new("PART");
    block.handle = document.allocate_handle();
    let owner = block.handle;
    document.block_records.add(block).unwrap();
    let mut entity = EntityType::Unknown(Box::new(UnknownEntity::new("ACME_SHEET")));
    entity.common_mut().owner_handle = owner;
    entity.common_mut().color = AcadColor::ByBlock;
    entity.common_mut().invisible = invisible;
    entity.common_mut().graphic_data = Some(preview(records));
    let member = document.add_entity(entity).unwrap();
    let mut insert = Insert::new("PART", Vector3::new(100.0, 0.0, 0.0));
    insert.common.color = AcadColor::Index(3);
    insert.set_x_scale(scale);
    insert.set_y_scale(scale);
    insert.set_z_scale(scale);
    insert.rotation = angle;
    let handle = document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    let mut ranks = crate::scene::slot_table::DrawDepthMap::default();
    ranks.insert(member.value(), [0.0, 0.5]);
    let background = [0.0, 0.0, 0.0, 1.0];
    let cache = BlockCache::build(
        &document,
        BlockBuild { bg_color: background, ..BlockBuild::new(&ranks) },
    );
    crate::scene::convert::tess::tessellate_entity(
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
    )
}

/// An application object in a block draws the preview it carries, placed by
/// the insert, as one placed in the drawing itself does.
#[test]
fn an_application_object_in_a_block_draws_its_preview() {
    let run = points(&[[0.0, 0.0], [4.0, 0.0], [4.0, 2.0]]);
    let wires = drawn(&[(6, run.clone())], false);
    let stroke = wires
        .iter()
        .find(|wire| !wire.points.is_empty())
        .expect("the preview is drawn");
    assert_eq!(stroke.point_world(0, 1.0).x, 100.0);
    // ByBlock primitive of a ByBlock object: the insert's own colour.
    assert_eq!(stroke.color[..3], [0.0, 1.0, 0.0]);

    assert!(drawn(&[(6, run)], true)
        .iter()
        .all(|wire| wire.points.is_empty()));
}

/// A primitive with traits of its own keeps them, whatever the insert has,
/// and a filled area lies under the outline drawn with it.
#[test]
fn a_preview_in_a_block_keeps_its_traits_and_order() {
    let square = points(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    let wires = drawn(
        &[(14, word(1)), (23, word(200)), (20, word(1)), (7, square)],
        false,
    );
    let fill = wires
        .iter()
        .find(|wire| !wire.fill_tris.is_empty())
        .expect("the filled area is drawn");
    let outline = wires
        .iter()
        .find(|wire| !wire.points.is_empty())
        .expect("the outline is drawn");
    for wire in [fill, outline] {
        assert_eq!(wire.color[..3], [1.0, 0.0, 0.0]);
        assert_eq!(wire.aci, 1);
    }
    let width = crate::scene::view::render::lineweight_to_px(&LineWeight::Value(200));
    assert_eq!(outline.line_weight_px, width);
    assert!(fill.depth_override() < outline.depth_override());
}

/// A TrueType label keeps its filled letters in a block: they follow the
/// insert's place, scale and turn, take its colour when ByBlock and keep
/// their own otherwise, lie over the mask, and hide with the object.
#[test]
fn a_label_in_a_block_is_drawn_in_its_typeface() {
    use crate::scene::convert::tess::proxy_text_tests::{family, label};
    let family = family();
    let mask = points(&[[0.0, 0.0], [50.0, 0.0], [50.0, 9.0], [0.0, 9.0]]);
    let records = [
        (20, word(1)),
        (7, mask),
        label("Wall 12", 5.0, 0.0, &family, ""),
        (14, word(1)),
        label("Door", 60.0, 0.0, &family, ""),
    ];
    let wires = placed(&records, false, 2.0, std::f64::consts::FRAC_PI_2);
    let corners = |rgb: [f32; 3]| -> Vec<[f64; 2]> {
        let vertices = wires.iter().flat_map(|wire| wire.text_verts.iter());
        vertices
            .filter(|vertex| vertex.color[..3] == rgb)
            .map(|vertex| [0, 1].map(|i| vertex.pos[i] as f64 + vertex.pos_low[i] as f64))
            .collect()
    };
    for (text, x, rgb) in [
        ("Wall 12", 5.0, [0.0, 1.0, 0.0]),
        ("Door", 60.0, [1.0, 0.0, 0.0]),
    ] {
        let (quads, _) = crate::text::glyph_quads::layout_glyph_quads_shared(
            9.0, 0.0, 1.0, 0.0, 1.0, &family, false, text,
        );
        let expected: Vec<_> = quads.iter().flat_map(|quad| quad.corners).collect();
        let drawn = corners(rgb);
        assert!(!expected.is_empty());
        assert_eq!(drawn.len(), expected.len(), "{text}");
        for ([drawn_x, drawn_y], [quad_x, quad_y]) in drawn.into_iter().zip(expected) {
            assert!((drawn_x - (100.0 - 2.0 * quad_y as f64)).abs() < 1e-3);
            assert!((drawn_y - 2.0 * (x + quad_x as f64)).abs() < 1e-3);
        }
    }

    let mask = wires.iter().find(|wire| !wire.fill_tris.is_empty());
    let mask = mask.expect("the mask is drawn").depth_override();
    let mut letters = wires.iter().filter(|wire| !wire.text_verts.is_empty());
    assert!(letters.all(|wire| mask < wire.depth_override()));

    assert!(placed(&records, true, 2.0, 0.0)
        .iter()
        .all(|wire| wire.text_verts.is_empty()));
}
