//! A paragraph that does not lie level is drawn in its plane as it is drawn on the
//! level, with all that goes with it, and explodes there (measured).

use document::entities::{AttachmentPoint, MText};
use document::types::{Color, Vector3};
use document::{Document, EntityType, Handle};
use glam::DVec3;

use super::multileader_plane_tests::{assert_stands, planes, points};
use super::tessellate::tessellate;
use crate::display::wire_model::WireModel;
use crate::entities::bounds::entity_bounds_in;
use crate::entities::transform::WorkingPlane;
use crate::scene::explode::explode_entity;

fn drawn(entity: &EntityType, scale: f32) -> Vec<WireModel> {
    tessellate(
        &Document::default(),
        Handle::default(),
        entity,
        false,
        [1.0; 4],
        0.0,
        [0.0; 8],
        1.0,
        scale,
        None,
        None,
        [0.0, 0.0, 0.0, 1.0],
        false,
        Default::default(),
    )
}

/// Paragraphs with all that is drawn about their letters.
fn paragraphs() -> [(&'static str, EntityType); 7] {
    let text = |value: &str| {
        let mut text = MText::with_value(value, Vector3::new(3.0, 4.0, 0.0));
        text.height = 2.0;
        text
    };
    let mut masked = text("PLAIN\\Pletters");
    masked.background_fill_flags = 0x11;
    masked.background_scale = 1.5;
    masked.background_color = Color::from_index(2);
    let mut wrapped = text("one two three four five");
    wrapped.rectangle_width = 12.0;
    wrapped.attachment_point = AttachmentPoint::MiddleCenter;
    let mut turned = text("TURNED\\Pin it");
    turned.rotation = 0.7;
    turned.attachment_point = AttachmentPoint::BottomRight;
    let mut columns = text("a\\Pb\\Pc\\Pd");
    columns.column_data.column_type = 1;
    columns.column_data.column_count = 2;
    columns.column_data.width = 10.0;
    columns.column_data.gutter = 2.0;
    columns.column_data.heights = vec![6.0; 2];
    columns.rectangle_height = Some(6.0);
    [
        ("two lines", text("AB12\\PHop g")),
        ("a line under it", text("{\\LABC} def")),
        ("a fraction", text("a \\S1/2; b")),
        ("a mask and a frame", masked),
        ("a width", wrapped),
        ("an angle", turned),
        ("columns", columns),
    ]
    .map(|(name, text)| (name, EntityType::MText(Box::new(text))))
}

/// `text` as MTEXT leaves it when the working plane is `plane`.
fn placed(text: &EntityType, plane: WorkingPlane) -> EntityType {
    plane.place_entity(text.clone())
}

#[test]
fn a_paragraph_is_drawn_in_its_plane() {
    for plane in planes() {
        for (name, text) in paragraphs() {
            for scale in [1.0, 2.5] {
                let points = |text| drawn(text, scale).iter().map(points).collect::<Vec<_>>();
                let level = points(&text);
                assert!(level.iter().flatten().count() > 10, "{name}");
                assert_stands(name, plane, &level, &points(&placed(&text, plane)));
            }
        }
    }
}

/// The box it is found and zoomed to by holds its letters. A mask goes past them.
#[test]
fn the_box_of_a_paragraph_holds_its_letters_in_its_plane() {
    for plane in planes() {
        for (name, text) in paragraphs().into_iter().filter(|(name, _)| !name.contains("mask")) {
            let text = placed(&text, plane);
            let (low, high) = entity_bounds_in(&Document::default(), &text);
            let (low, high) = (DVec3::from(low), DVec3::from(high));
            // The cells of the letters are larger than their strokes, by less than
            // a letter is high.
            let slack = DVec3::splat(2.0);
            for at in drawn(&text, 1.0).iter().flat_map(points) {
                assert!(
                    at.cmpge(low - slack).all() && at.cmple(high + slack).all(),
                    "{name} in {}: {at} is out of {low} {high}",
                    plane.z
                );
            }
        }
    }
}

/// Its lines go on as TEXT of the same plane, each where the paragraph drew it.
#[test]
fn a_paragraph_explodes_in_its_plane() {
    let document = Document::default();
    for plane in planes() {
        for (name, text) in paragraphs() {
            let pieces = |text: &EntityType| {
                let lines = explode_entity(text, &document);
                assert!(!lines.is_empty(), "{name}");
                for line in &lines {
                    let EntityType::Text(line) = line else {
                        panic!("{name}: a {}", line.as_entity().entity_type());
                    };
                    assert_eq!(line.generation_flags, 0, "{name}");
                }
                let drawn = lines.iter().flat_map(|line| drawn(line, 1.0));
                drawn.map(|wire| points(&wire)).collect::<Vec<_>>()
            };
            assert_stands(name, plane, &pieces(&text), &pieces(&placed(&text, plane)));
        }
    }
}

/// The attribute of a block on a roof is drawn on it. It fell to the ground.
#[test]
fn an_attribute_is_drawn_at_its_height() {
    use document::entities::{AttributeDefinition, AttributeEntity};
    let at = Vector3::new(3.0, 4.0, 50.0);
    let mut value = AttributeEntity::new("N".into(), "B-07".into());
    (value.insertion_point, value.alignment_point, value.height) = (at, at, 2.0);
    let mut definition = AttributeDefinition::new("N".into(), "Number".into(), "B-07".into());
    (definition.insertion_point, definition.alignment_point, definition.height) = (at, at, 2.0);
    for text in [EntityType::AttributeEntity(Box::new(value)), EntityType::AttributeDefinition(Box::new(definition))] {
        let drawn: Vec<DVec3> = drawn(&text, 1.0).iter().flat_map(points).collect();
        assert!(!drawn.is_empty(), "nothing drawn");
        assert!(drawn.iter().all(|at| (at.z - 50.0).abs() < 1e-6), "{drawn:?}");
    }
}

/// The text of a dimension of an elevation stands in it, in the block a file holds
/// too, where it is a paragraph.
#[test]
fn the_text_of_a_dimension_stands_in_its_plane() {
    use document::entities::{Dimension, DimensionAligned};
    let mut level = DimensionAligned::new(Vector3::ZERO, Vector3::new(20.0, 0.0, 0.0));
    level.definition_point = Vector3::new(20.0, 10.0, 0.0);
    let level = EntityType::Dimension(Box::new(Dimension::Aligned(level)));
    let document = Document::default();
    for plane in planes() {
        let dimension = placed(&level, plane);
        let pieces = explode_entity(&dimension, &document);
        let texts = pieces.iter().filter(|piece| {
            matches!(piece, EntityType::MText(_) | EntityType::Text(_))
        });
        let letters: Vec<DVec3> =
            texts.flat_map(|text| drawn(text, 1.0)).flat_map(|wire| points(&wire)).collect();
        assert!(!letters.is_empty(), "no text in {}", plane.z);
        for at in letters {
            let off = (at - plane.origin).dot(plane.z);
            assert!(off.abs() < 1e-3, "{off} off the plane of {}", plane.z);
        }
    }
}
