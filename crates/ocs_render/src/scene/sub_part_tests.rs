//! Ctrl+click on a solid selects the face or edge under the cursor: only
//! that part is selected and highlighted, and a second click drops it.

use super::Scene;
use document::entities::{AcisData, Solid3D};
use document::EntityType;
use glam::DVec3;

fn box_scene() -> (Scene, document::Handle) {
    // A 2 × 1 × 1.5 box centred on the origin.
    let body = crate::scene::model::solid_model::box_solid([0.0; 3], 2.0, 1.0, 1.5).expect("box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.acis_data = AcisData::from_sat(&sat.to_sat_string());
    let mut scene = Scene::new();
    let handle = scene.add_entity(EntityType::Solid3D(solid));
    (scene, handle)
}

#[test]
fn ctrl_click_selects_a_face_or_an_edge_of_a_solid() {
    let (mut scene, handle) = box_scene();
    // The middle of the top face.
    let top = DVec3::new(0.0, 0.0, 0.75);
    assert!(scene.toggle_sub_part(handle, top));
    assert!(scene.session.selection_set.selected.contains(&handle));
    let parts = scene.session.picked_parts(handle).expect("part picked").clone();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts.keys().next().unwrap() & ocs_session::SUB_PART_EDGE, 0, "a face");
    let outline = scene.picked_part_points(handle).expect("highlight");
    assert!(outline.iter().filter(|p| p[0].is_finite()).all(|p| (p[2] - 0.75).abs() < 1e-6));

    // Right by an edge of the top face: that edge joins.
    assert!(scene.toggle_sub_part(handle, DVec3::new(0.0, 0.49, 0.75)));
    let parts = scene.session.picked_parts(handle).unwrap();
    assert_eq!(parts.len(), 2);
    assert!(parts.keys().any(|part| part & ocs_session::SUB_PART_EDGE != 0));

    // Clicking both again drops them, and the solid with them.
    assert!(scene.toggle_sub_part(handle, top));
    assert!(scene.toggle_sub_part(handle, DVec3::new(0.0, 0.49, 0.75)));
    assert!(scene.session.picked_parts(handle).is_none());
    assert!(!scene.session.selection_set.selected.contains(&handle));
}
