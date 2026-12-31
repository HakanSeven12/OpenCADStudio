use super::*;
use crate::entities::transform::EntityTransform;
use document::entities::{LwPolyline, Viewport};
use glam::DVec3;

fn clipped_viewport(scene: &mut Scene) -> (Handle, Handle) {
    let mut boundary = LwPolyline::new();
    boundary.add_point(document::types::Vector2::new(0.0, 0.0));
    boundary.add_point(document::types::Vector2::new(10.0, 0.0));
    boundary.add_point(document::types::Vector2::new(5.0, 8.0));
    boundary.is_closed = true;
    let boundary = scene.add_entity(EntityType::LwPolyline(boundary));
    let mut viewport = Viewport::new();
    viewport.clip_boundary_handle = boundary;
    viewport.status.non_rectangular_clipping = true;
    let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    (viewport, boundary)
}

fn clip_of(scene: &Scene, viewport: Handle) -> Handle {
    match scene.session.document.get_entity(viewport) {
        Some(EntityType::Viewport(v)) => v.clip_boundary_handle,
        other => panic!("expected a viewport, got {other:?}"),
    }
}

#[test]
fn copied_viewport_is_clipped_by_the_copied_boundary() {
    let mut scene = Scene::new();
    let (viewport, boundary) = clipped_viewport(&mut scene);
    let copies = scene.copy_entities(
        &[viewport, boundary],
        &EntityTransform::Translate(DVec3::new(100.0, 0.0, 0.0)),
    );
    let copied_viewport = copies
        .iter()
        .copied()
        .find(|&h| matches!(scene.session.document.get_entity(h), Some(EntityType::Viewport(_))))
        .expect("copied viewport");
    let copied_boundary = copies
        .iter()
        .copied()
        .find(|&h| {
            matches!(
                scene.session.document.get_entity(h),
                Some(EntityType::LwPolyline(_))
            )
        })
        .expect("copied boundary");
    assert_eq!(clip_of(&scene, copied_viewport), copied_boundary);
    assert_eq!(clip_of(&scene, viewport), boundary);
}
