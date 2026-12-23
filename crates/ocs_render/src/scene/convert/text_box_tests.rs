//! What is drawn about a text: its background and its frame.

use document::entities::MText;
use document::types::{Color, Vector3};
use document::{Document, EntityType, Handle};

use super::tessellate::tessellate;
use crate::display::wire_model::WireModel;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// The points of a wire, end to end.
fn points(wire: &WireModel) -> Vec<[f32; 2]> {
    let ends = wire.points.iter().filter(|point| point[0].is_finite());
    ends.map(|point| [point[0], point[1]]).collect()
}

/// How wide and how high what a wire fills is.
fn filled(wire: &WireModel) -> [f32; 2] {
    [0, 1].map(|axis| {
        let along = wire.fill_tris.iter().map(|point| point[axis]);
        along.clone().fold(f32::MIN, f32::max) - along.fold(f32::MAX, f32::min)
    })
}

/// A background stands its scale less one, in text heights, off the box of its
/// text; a frame without a background half a height, and one with it goes along
/// (measured).
#[test]
fn a_background_and_its_frame_stand_off_the_box() {
    let mut text = MText::with_value("LABEL", Vector3::ZERO);
    text.height = 2.0;
    text.rectangle_width = 30.0;
    text.rectangle_height = Some(8.0);
    text.background_scale = 1.25;
    text.background_color = Color::from_index(2);
    let boxes = |flags: i32| {
        let mut text = text.clone();
        text.background_fill_flags = flags as _;
        let entity = EntityType::MText(Box::new(text));
        let (document, handle) = (Document::default(), Handle::default());
        let options = Default::default();
        let wires = tessellate(
            &document, handle, &entity, false, RED, 0.0, [0.0; 8], 1.0, 1.0, None, None, BLACK,
            false, options,
        );
        let fill = wires
            .iter()
            .find(|wire| wire.fill_tris.len() == 6)
            .map(filled);
        let frame = wires.iter().map(points).find(|points| points.len() == 5);
        (
            fill,
            frame.map(|corners| [corners[2][0] - corners[0][0], corners[2][1] - corners[0][1]]),
        )
    };
    assert_eq!(boxes(0), (None, None));
    assert_eq!(boxes(1), (Some([31.0, 9.0]), None));
    assert_eq!(boxes(16), (None, Some([32.0, 10.0])));
    assert_eq!(boxes(17), (Some([31.0, 9.0]), Some([31.0, 9.0])));
}
