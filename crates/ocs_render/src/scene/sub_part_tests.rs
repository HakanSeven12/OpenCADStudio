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
    let handle = scene.add_entity(EntityType::Solid3D(Box::new(solid)));
    (scene, handle)
}

/// A Ctrl+click at `point` of the solid; whether it named a part.
fn toggle(scene: &mut Scene, handle: document::Handle, point: DVec3) -> bool {
    let pick = super::sub_select::SubPick {
        to_screen: &|p: DVec3| [p.x, p.y],
        at: [point.x, point.y],
        reach: 0.0,
        modes: ocs_session::SubModes(11),
    };
    let key = scene.sub_part_at(handle, &pick, Some(point));
    key.inspect(|&key| scene.toggle_sub(handle, key, point)).is_some()
}

#[test]
fn ctrl_click_selects_a_face_or_an_edge_of_a_solid() {
    let (mut scene, handle) = box_scene();
    // The middle of the top face.
    let top = DVec3::new(0.0, 0.0, 0.75);
    assert!(toggle(&mut scene, handle, top));
    assert!(scene.session.selection_set.selected.contains(&handle));
    let parts = scene.session.picked_parts(handle).expect("part picked").clone();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts.keys().next().unwrap() & ocs_session::SUB_PART_EDGE, 0, "a face");
    let outline = scene.picked_part_points(handle).expect("highlight");
    assert!(outline.iter().filter(|p| p[0].is_finite()).all(|p| (p[2] - 0.75).abs() < 1e-6));

    // Right by an edge of the top face: that edge joins.
    assert!(toggle(&mut scene, handle, DVec3::new(0.0, 0.49, 0.75)));
    let parts = scene.session.picked_parts(handle).unwrap();
    assert_eq!(parts.len(), 2);
    assert!(parts.keys().any(|part| part & ocs_session::SUB_PART_EDGE != 0));

    // Clicking both again drops them, and the solid with them.
    assert!(toggle(&mut scene, handle, top));
    assert!(toggle(&mut scene, handle, DVec3::new(0.0, 0.49, 0.75)));
    assert!(scene.session.picked_parts(handle).is_none());
    assert!(!scene.session.selection_set.selected.contains(&handle));
}

mod picks {
    use super::*;
    use crate::entities::transform::EntityTransform;
    use crate::scene::sub_select::SubPick;
    use document::entities::{Mesh, MeshFace, Polyline3D};
    use document::types::Vector3;
    use ocs_session::{SubModes, SUB_PART_EDGE, SUB_PART_VERTEX};

    fn pick(at: [f64; 2], modes: u8) -> SubPick<'static> {
        SubPick { to_screen: &|p: DVec3| [p.x, p.z], at, reach: 0.5, modes: SubModes(modes) }
    }

    fn route() -> (Scene, document::Handle) {
        let points = [[0.0, 0.0, 0.0], [10.0, 0.0, 10.0], [20.0, 5.0, 10.0]];
        let route = Polyline3D::from_points(points.map(|p| Vector3::new(p[0], p[1], p[2])).to_vec());
        let mut scene = Scene::new();
        let handle = scene.add_entity(EntityType::Polyline3D(Box::new(route)));
        (scene, handle)
    }

    fn positions(scene: &Scene, handle: document::Handle) -> Vec<[f64; 3]> {
        match scene.session.document.get_entity(handle) {
            Some(EntityType::Polyline3D(p)) => {
                p.vertices.iter().map(|v| [v.position.x, v.position.y, v.position.z]).collect()
            }
            _ => panic!("a 3D polyline"),
        }
    }

    /// Seen from the front, where plan would find another segment.
    #[test]
    fn a_segment_or_a_vertex_of_a_3d_polyline_is_picked_as_it_shows() {
        let (mut scene, handle) = route();
        assert_eq!(scene.sub_part_at(handle, &pick([5.0, 5.1], 15), None), Some(0));
        assert_eq!(scene.sub_part_at(handle, &pick([10.1, 10.0], 15), None), Some(1 | SUB_PART_VERTEX));
        assert_eq!(scene.sub_part_at(handle, &pick([10.1, 10.0], SubModes::EDGES), None), Some(1));
        assert_eq!(scene.sub_part_at(handle, &pick([5.0, 5.1], SubModes::VERTICES), None), None);
        assert_eq!(scene.sub_part_at(handle, &pick([5.0, 5.1], SubModes::FACES), None), None);

        // Measured along the true length.
        scene.toggle_sub(handle, 0, DVec3::ZERO);
        let found = scene.sub_measure(&[handle]);
        assert_eq!((found.segments, found.vertices), (1, 0));
        assert!((found.length - 200.0_f64.sqrt()).abs() < 1e-12);
        assert_eq!(found.ends, Some((DVec3::ZERO, DVec3::new(10.0, 0.0, 10.0))));
        scene.toggle_sub(handle, 0, DVec3::ZERO);
        assert!(!scene.session.selection_set.selected.contains(&handle));

        // Only the picked vertex moves.
        scene.toggle_sub(handle, 1 | SUB_PART_VERTEX, DVec3::ZERO);
        let left = scene.transform_picked_segments(&[handle], &EntityTransform::Translate(DVec3::new(0.0, 1.0, 2.0)));
        assert!(left.is_empty());
        assert_eq!(positions(&scene, handle), [[0.0, 0.0, 0.0], [10.0, 1.0, 12.0], [20.0, 5.0, 10.0]]);

        // Erased, its neighbours join.
        let rest = scene.polyline_without_picked_segments(handle).unwrap();
        assert!(matches!(&rest[..], [EntityType::Polyline3D(p)] if p.vertices.len() == 2));
    }

    #[test]
    fn the_modes_say_which_part_of_a_solid_a_pick_takes() {
        let (mut scene, handle) = box_scene();
        let corner = DVec3::new(0.99, 0.49, 0.75);
        let mut at = |point: DVec3, modes: u8| scene.sub_part_at(handle, &pick([0.0; 2], modes), Some(point));
        let bits = SUB_PART_EDGE | SUB_PART_VERTEX;
        assert_eq!(at(corner, 15).unwrap() & bits, SUB_PART_VERTEX);
        assert_eq!(at(corner, SubModes::EDGES).unwrap() & bits, SUB_PART_EDGE);
        assert_eq!(at(corner, SubModes::FACES).unwrap() & bits, 0);
        let middle = DVec3::new(0.0, 0.0, 0.75);
        assert_eq!(at(middle, 15).unwrap() & bits, 0);
        assert_eq!(at(middle, SubModes::EDGES | SubModes::VERTICES), None);

        // All of one kind, each named again by its own point.
        for (modes, count) in [(SubModes::FACES, 6), (SubModes::EDGES, 12), (SubModes::VERTICES, 8)] {
            let parts = scene.sub_parts_of(handle, SubModes(modes));
            assert_eq!(parts.len(), count);
            for (key, point) in parts {
                assert_eq!(scene.sub_part_at(handle, &pick([0.0; 2], modes), Some(point)), Some(key));
            }
        }
        let faces = scene.sub_parts_of(handle, SubModes(SubModes::FACES));
        scene.pick_subs(handle, &faces, true);
        assert!((scene.sub_measure(&[handle]).area - 2.0 * (2.0 + 3.0 + 1.5)).abs() < 1e-6);

        // Under a point of the front view: the near and the far face.
        let near = scene.sub_parts_under(handle, &pick([0.1, 0.1], SubModes::FACES), &|p| p.y, DVec3::ZERO);
        assert_eq!(near.iter().map(|(_, p)| p.y.round()).collect::<Vec<_>>(), [-1.0, 1.0]);
    }

    /// A window round the top takes the top face, not its edges and corners
    /// beside it.
    #[test]
    fn a_window_takes_the_largest_parts_inside_it() {
        let (mut scene, handle) = box_scene();
        let front = |p: DVec3| [p.x, p.z];
        assert!(scene.add_box_subs(handle, front, [-2.0, 0.5], [2.0, 1.0], false, SubModes(11)));
        assert_eq!(scene.session.picked_parts(handle).unwrap().len(), 1);
        scene.session.deselect_all();
        assert!(scene.add_box_subs(handle, front, [-2.0, 0.5], [2.0, 1.0], false, SubModes(SubModes::EDGES)));
        assert_eq!(scene.session.picked_parts(handle).unwrap().len(), 4);
    }

    #[test]
    fn a_mesh_moves_and_loses_only_its_picked_parts() {
        let mut mesh = Mesh::new();
        mesh.vertices = [[0., 0.], [1., 0.], [2., 0.], [0., 1.], [1., 1.], [2., 1.]]
            .map(|p| Vector3::new(p[0], p[1], 0.0))
            .to_vec();
        mesh.faces = vec![MeshFace::new(vec![0, 1, 4, 3]), MeshFace::new(vec![1, 2, 5, 4])];
        let mut scene = Scene::new();
        let handle = scene.add_entity(EntityType::Mesh(Box::new(mesh)));
        let key = scene.sub_part_at(handle, &pick([0.0; 2], 15), Some(DVec3::new(1.5, 0.5, 0.0))).unwrap();
        assert_eq!(key, 1);
        scene.toggle_sub(handle, key, DVec3::ZERO);
        let rest = scene.mesh_without_picked_parts(handle).unwrap();
        assert!(matches!(&rest[..], [EntityType::Mesh(m)] if m.faces.len() == 1 && m.vertices.len() == 4));
        scene.transform_picked_segments(&[handle], &EntityTransform::Translate(DVec3::Z));
        let Some(EntityType::Mesh(mesh)) = scene.session.document.get_entity(handle) else { panic!() };
        assert_eq!(mesh.vertices.iter().map(|v| v.z).collect::<Vec<_>>(), [0.0, 1.0, 1.0, 0.0, 1.0, 1.0]);
    }
}
