use super::*;
use crate::scene::{block_distance_parameter as distance, Scene};
use document::entities::Insert;
use document::{DwgReader, DwgWriter};
use std::io::Cursor;

// Author a crossing frame, reload the native bindings and drive the inserted block.
fn stretched(entity: EntityType, expected: &[i32]) -> EntityType {
    let mut scene = Scene::new();
    scene.define_block_raw("STRETCH_TEST", Vector3::ZERO, vec![entity]);
    let mut doc = scene.session.document;
    let block = doc.block_records.get("STRETCH_TEST").unwrap();
    let (def, h) = (block.handle, block.entity_handles[0]);
    let end = Vector3::new(10., 0., 0.);
    let parameter = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        end,
        end,
    )
    .unwrap();
    let action = create_with_frame(
        &mut doc,
        def,
        Kind::Stretch,
        parameter,
        &[h],
        DVec3::ZERO,
        Some([DVec3::new(8., -1., 0.), DVec3::new(12., 30., 0.)]),
    )
    .unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Insert::new(
            "STRETCH_TEST",
            Vector3::ZERO,
        )))
        .unwrap();
    let doc = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
        .read()
        .unwrap();
    let ObjectType::DynamicBlock(o) = &doc.objects[&action] else {
        panic!()
    };
    let DynamicBlockData::StretchAction(a) = &o.data else {
        panic!()
    };
    assert_eq!(
        a.handles.iter().find(|b| b.handle == h).unwrap().indexes,
        expected
    );
    let result = instance::evaluate(&doc, insert, parameter, DVec3::new(15., 0., 0.))
        .unwrap()
        .unwrap();
    let EntityType::Insert(reference) = result.get_entity(insert).unwrap() else {
        panic!()
    };
    let block = result.block_records.get(&reference.block_name).unwrap();
    result.get_entity(block.entity_handles[0]).unwrap().clone()
}

#[test]
fn stretch_leader_vertices() {
    let mut l = document::entities::Leader::default();
    l.vertices = vec![
        Vector3::ZERO,
        Vector3::new(10., 9., 0.),
        Vector3::new(10., 10., 0.),
    ];
    let EntityType::Leader(l) = stretched(EntityType::Leader(l), &[1, 2]) else {
        panic!()
    };
    assert_eq!(
        l.vertices,
        [
            Vector3::ZERO,
            Vector3::new(15., 9., 0.),
            Vector3::new(15., 10., 0.)
        ]
    );
}

#[test]
fn stretch_3d_polyline_preserves_vertex_elevations() {
    let p = document::entities::Polyline3D::from_points(vec![
        Vector3::ZERO,
        Vector3::new(10., 3., 1.),
        Vector3::new(10., 4., 2.),
    ]);
    let EntityType::Polyline3D(p) = stretched(EntityType::Polyline3D(p), &[1, 2]) else {
        panic!()
    };
    assert_eq!(p.vertices[0].position, Vector3::ZERO);
    assert_eq!(p.vertices[1].position, Vector3::new(15., 3., 1.));
    assert_eq!(p.vertices[2].position, Vector3::new(15., 4., 2.));
}

#[test]
fn stretch_multiline_rebuilds_joints() {
    let m = document::entities::MLine::from_points(&[
        Vector3::ZERO,
        Vector3::new(10., 6., 0.),
        Vector3::new(10., 8., 0.),
    ]);
    let EntityType::MLine(m) = stretched(EntityType::MLine(m), &[1, 2]) else {
        panic!()
    };
    assert_eq!(m.start_point, Vector3::ZERO);
    assert_eq!(m.vertices[1].position, Vector3::new(15., 6., 0.));
    assert_eq!(m.vertices[2].position, Vector3::new(15., 8., 0.));
    let dir = m.vertices[0].direction;
    assert!((dir.y / dir.x - 0.4).abs() < 1e-9);
}

#[test]
fn stretch_face_corners() {
    let a = Vector3::ZERO;
    let d = Vector3::new(0., 19., 0.);
    let face = document::entities::Face3D::new(
        a,
        Vector3::new(10., 18., 0.),
        Vector3::new(10., 19., 0.),
        d,
    );
    let EntityType::Face3D(f) = stretched(EntityType::Face3D(face), &[1, 2]) else {
        panic!()
    };
    assert_eq!(f.first_corner, a);
    assert_eq!(f.second_corner, Vector3::new(15., 18., 0.));
    assert_eq!(f.third_corner, Vector3::new(15., 19., 0.));
    assert_eq!(f.fourth_corner, d);
}

#[test]
fn stretch_construction_line_origins() {
    let base = Vector3::new(10., 14., 0.);
    let mut ray = document::entities::Ray::default();
    ray.base_point = base;
    ray.direction = Vector3::UNIT_Y;
    let mut line = document::entities::XLine::default();
    line.base_point = base;
    line.direction = Vector3::UNIT_Y;
    let EntityType::Ray(r) = stretched(EntityType::Ray(ray), &[0]) else {
        panic!()
    };
    let EntityType::XLine(l) = stretched(EntityType::XLine(line), &[0]) else {
        panic!()
    };
    assert_eq!(r.base_point, Vector3::new(15., 14., 0.));
    assert_eq!(l.base_point, r.base_point);
    assert_eq!(r.direction, Vector3::UNIT_Y);
    assert_eq!(l.direction, r.direction);
}
