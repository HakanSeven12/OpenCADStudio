//! OLEFRAME says whether the outline of an OLE picture shows and plots. A
//! picture inside a block follows it as one placed on its own does.

use super::*;
use document::entities::{Insert, Ole2Frame};
use document::types::Vector3;

fn picture() -> EntityType {
    let mut ole = Ole2Frame::new();
    ole.upper_left_corner = Vector3::new(0.0, 40.0, 0.0);
    ole.lower_right_corner = Vector3::new(80.0, 0.0, 0.0);
    EntityType::Ole2Frame(Box::new(ole))
}

fn reference(block: &str) -> EntityType {
    EntityType::Insert(Box::new(Insert::new(block, Vector3::ZERO)))
}

/// Whether the outline of the one picture in `scene` shows, and whether it
/// plots, at `frame`.
fn outline(scene: &mut Scene, frame: Option<i16>) -> (bool, bool) {
    if let Some(frame) = frame {
        crate::entities::drawing_vars::set_drawing_variable(
            &mut scene.session.document,
            "OLEFRAME",
            &frame.to_string(),
        );
        scene.bump_geometry();
    }
    let wires = scene.entity_wires();
    let lines: Vec<_> = crate::scene::model::instance_model::expand_stubs(&wires)
        .iter()
        .filter(|wire| !wire.points.is_empty())
        .map(|wire| wire.plot_visible)
        .collect();
    (!lines.is_empty(), lines.contains(&true))
}

fn check(place: impl Fn(&mut Scene)) {
    for (frame, expected) in [
        (None, (true, false)),
        (Some(0), (false, false)),
        (Some(1), (true, true)),
        (Some(2), (true, false)),
    ] {
        let mut scene = Scene::new();
        place(&mut scene);
        assert_eq!(outline(&mut scene, frame), expected, "OLEFRAME {frame:?}");
    }
}

#[test]
fn the_outline_of_a_picture_follows_oleframe() {
    check(|scene| {
        scene.add_entity(picture());
    });
}

#[test]
fn the_outline_of_a_picture_in_a_block_follows_oleframe() {
    check(|scene| {
        scene.define_block_raw("LOGO", Vector3::ZERO, vec![picture()]);
        scene.add_entity(reference("LOGO"));
    });
}

#[test]
fn the_outline_of_a_picture_in_a_nested_block_follows_oleframe() {
    check(|scene| {
        scene.define_block_raw("LOGO", Vector3::ZERO, vec![picture()]);
        scene.define_block_raw("SHEET", Vector3::ZERO, vec![reference("LOGO")]);
        scene.add_entity(reference("SHEET"));
    });
}
