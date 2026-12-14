//! Dragging the text grip of a dimension whose text is automatic.

use document::types::Vector3;
use document::EntityType;

use crate::scene::{GripApply, Scene};

/// An angular dimension's automatic text stores no point. Dragged by its
/// grip, it moves from where it shows (where the grip is drawn), not from the
/// drawing's origin, and the arc stays where it was.
#[test]
fn automatic_angular_text_drags_from_where_it_shows() {
    let mut scene = Scene::new();
    let o = glam::DVec3::new(1000.0, 500.0, 0.0);
    let Some(EntityType::Dimension(mut dim)) =
        crate::entities::dimension::build::angular::angular_three_point_entity(
            o,
            o + glam::DVec3::new(3.23, 5.95, 0.0),
            o + glam::DVec3::new(12.5, 0.52, 0.0),
            o + glam::DVec3::new(5.04, 3.15, 0.0),
            None,
        )
    else {
        panic!("an angular dimension");
    };
    dim.base_mut().text_middle_point = Vector3::new(0.0, 0.0, 0.0);
    let handle = scene.add_entity(EntityType::Dimension(dim));
    let shown = {
        let Some(EntityType::Dimension(dim)) = scene.session.document.get_entity(handle) else {
            panic!("the dimension");
        };
        crate::entities::dimension::dimension_text_grip_position(dim, &scene.session.document, 1.0)
            .expect("the text grip")
    };
    let shown = glam::DVec3::new(shown.x, shown.y, shown.z);
    assert!((shown - o).length() < 20.0, "the grip shows by the arc: {shown:?}");

    let delta = glam::DVec3::new(1.5, 0.4, 0.0);
    scene.apply_grip(handle, 4, GripApply::Translate(delta));

    let Some(EntityType::Dimension(dim)) = scene.session.document.get_entity(handle) else {
        panic!("the dimension");
    };
    let p = dim.base().text_middle_point;
    let p = glam::DVec3::new(p.x, p.y, p.z);
    assert!(
        (p - (shown + delta)).length() < 1e-6,
        "text at {p:?}, expected {:?}",
        shown + delta
    );
}
