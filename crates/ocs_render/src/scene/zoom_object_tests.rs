//! ZOOM OBJECT frames what an entity draws, not where it is anchored.

use super::*;
use document::entities::{Insert, Line};
use document::tables::BlockRecord;
use document::types::Vector3;

/// A block drawn at survey coordinates and inserted at their negative: the
/// line lands at the origin while the insertion point sits 500 km away.
fn far_anchored_reference(scene: &mut Scene) -> Handle {
    let document = &mut scene.session.document;
    let mut block = BlockRecord::new("GEO");
    block.handle = document.allocate_handle();
    let owner = block.handle;
    document.block_records.add(block).unwrap();
    let mut line = Line::from_points(
        Vector3::new(500_000.0, 0.0, 0.0),
        Vector3::new(500_010.0, 0.0, 0.0),
    );
    line.common.owner_handle = owner;
    document.add_entity(EntityType::Line(line)).unwrap();
    scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "GEO",
        Vector3::new(-500_000.0, 0.0, 0.0),
    ))))
}

#[test]
fn zoom_object_frames_a_reference_by_its_content() {
    let mut scene = Scene::new();
    let reference = far_anchored_reference(&mut scene);
    assert!(scene.zoom_to_entities(&[reference]));
    let camera = scene.view_state.camera.borrow();
    assert!(
        camera.ortho_size() < 100.0 && (camera.target.x - 5.0).abs() < 10.0,
        "the view takes in the insertion point: target {:?}, half height {}",
        camera.target,
        camera.ortho_size()
    );
}

#[test]
fn zoom_object_in_a_layout_viewport_frames_a_reference_by_its_content() {
    let mut scene = Scene::new();
    let reference = far_anchored_reference(&mut scene);
    let mut viewport = document::entities::Viewport::new();
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 200.0;
    let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    scene.session.active_viewport = Some(viewport);
    assert!(scene.zoom_to_entities(&[reference]));
    let Some(EntityType::Viewport(viewport)) = scene.session.document.get_entity(viewport) else {
        panic!("the viewport is still there");
    };
    assert!(
        viewport.view_height < 100.0 && (viewport.view_target.x - 5.0).abs() < 10.0,
        "the viewport takes in the insertion point: target {:?}, view height {}",
        viewport.view_target,
        viewport.view_height
    );
}
