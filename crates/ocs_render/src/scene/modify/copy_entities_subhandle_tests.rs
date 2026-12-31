use super::*;
use crate::entities::transform::EntityTransform;
use document::entities::{
    AttributeEntity, Insert, PolyfaceFace, PolyfaceMesh, PolyfaceVertex, PolygonMeshEntity,
    PolygonMeshVertex,
};
use document::types::Vector3;
use glam::DVec3;

/// A polyface mesh as the DWG reader returns it: every vertex, face and
/// the SEQEND carry their own handle.
fn loaded_polyface(doc: &mut document::Document) -> PolyfaceMesh {
    let mut mesh = PolyfaceMesh::new();
    for (x, y) in [(20.0, 0.0), (30.0, 0.0), (30.0, 10.0), (20.0, 10.0)] {
        let mut v = PolyfaceVertex::new(Vector3::new(x, y, 0.0));
        v.common.handle = doc.allocate_handle();
        mesh.add_vertex(v);
    }
    let mut face = PolyfaceFace::quad(1, 2, 3, 4);
    face.common.handle = doc.allocate_handle();
    mesh.add_face(face);
    mesh.seqend_handle = Some(doc.allocate_handle());
    mesh
}

fn sub_handles(e: &EntityType) -> Vec<document::Handle> {
    match e {
        EntityType::Insert(ins) => ins
            .attributes
            .iter()
            .map(|a| a.common.handle)
            .chain(ins.seqend_handle)
            .collect(),
        EntityType::PolyfaceMesh(m) => m
            .vertices
            .iter()
            .map(|v| v.common.handle)
            .chain(m.faces.iter().map(|f| f.common.handle))
            .chain(m.seqend_handle)
            .collect(),
        EntityType::PolygonMesh(m) => m
            .vertices
            .iter()
            .map(|v| v.common.handle)
            .chain(m.seqend_handle)
            .collect(),
        EntityType::Polyline2D(p) => p.vertices.iter().map(|v| v.handle).chain(p.seqend_handle).collect(),
        EntityType::Polyline3D(p) => p.vertices.iter().map(|v| v.handle).chain(p.seqend_handle).collect(),
        _ => Vec::new(),
    }
}

/// COPY must give every stored sub-entity handle of the copy a new value.
/// The DWG writer reuses non-null sub-handles, so a shared one makes the
/// copy point at the source's vertices / SEQEND in the saved file.
#[test]
fn copy_gives_complex_entities_fresh_sub_handles() {
    let mut scene = Scene::new();
    let doc = &mut scene.session.document;

    let mesh = loaded_polyface(doc);
    let mut grid = PolygonMeshEntity::new();
    grid.m_vertex_count = 2;
    grid.n_vertex_count = 2;
    for (x, y) in [(40.0, 0.0), (40.0, 10.0), (50.0, 0.0), (50.0, 10.0)] {
        let mut v = PolygonMeshVertex::at(Vector3::new(x, y, 0.0));
        v.common.handle = doc.allocate_handle();
        grid.vertices.push(v);
    }
    grid.seqend_handle = Some(doc.allocate_handle());
    let mut flat = document::entities::Polyline2D::new();
    let mut spatial = document::entities::Polyline3D::new();
    for x in [60.0, 70.0] {
        let mut v = document::entities::Vertex2D::new(Vector3::new(x, 0.0, 0.0));
        v.handle = doc.allocate_handle();
        flat.vertices.push(v);
        let mut v = document::entities::Vertex3DPolyline::new(Vector3::new(x, 0.0, x));
        v.handle = doc.allocate_handle();
        spatial.vertices.push(v);
    }
    flat.seqend_handle = Some(doc.allocate_handle());
    spatial.seqend_handle = Some(doc.allocate_handle());
    let mut ins = Insert::new("B", Vector3::new(0.0, 0.0, 0.0));
    let mut att = AttributeEntity::new("TAG1".into(), "val".into());
    att.common.handle = doc.allocate_handle();
    ins.attributes.push(att);
    ins.seqend_handle = Some(doc.allocate_handle());

    let sources: Vec<document::Handle> = [
        EntityType::PolyfaceMesh(Box::new(mesh)),
        EntityType::PolygonMesh(grid),
        EntityType::Polyline2D(Box::new(flat)),
        EntityType::Polyline3D(Box::new(spatial)),
        EntityType::Insert(Box::new(ins)),
    ]
    .into_iter()
    .map(|e| doc.add_entity(e).unwrap())
    .collect();

    let copies = scene.copy_entities(
        &sources,
        &EntityTransform::Translate(DVec3::new(100.0, 0.0, 0.0)),
    );
    assert_eq!(copies.len(), sources.len());

    let mut seen = std::collections::HashSet::new();
    for h in sources.iter().chain(copies.iter()) {
        let subs = sub_handles(scene.session.document.get_entity(*h).unwrap());
        assert!(!subs.is_empty());
        for s in subs {
            assert!(!s.is_null(), "sub-handle of {h:?} must be set");
            assert!(
                seen.insert(s),
                "sub-handle {s:?} is shared between entities"
            );
        }
    }
}

/// End to end through DWG: two copies of a polyface each read back with
/// their own four vertices and face, at their own position.
#[test]
fn copied_polyfaces_keep_their_vertices_through_a_dwg_roundtrip() {
    let mut scene = Scene::new();
    let mesh = loaded_polyface(&mut scene.session.document);
    let src = scene
        .session.document
        .add_entity(EntityType::PolyfaceMesh(Box::new(mesh)))
        .unwrap();
    for dx in [100.0, 200.0] {
        scene.copy_entities(
            &[src],
            &EntityTransform::Translate(DVec3::new(dx, 0.0, 0.0)),
        );
    }

    let bytes = document::DwgWriter::write_to_vec(&scene.session.document).unwrap();
    let reopened = document::DwgReader::from_stream(std::io::Cursor::new(bytes))
        .read()
        .unwrap();
    let mut first_x: Vec<f64> = reopened
        .entities()
        .filter_map(|e| match e {
            EntityType::PolyfaceMesh(m) => {
                assert_eq!(m.vertices.len(), 4, "every polyface keeps its vertices");
                assert_eq!(m.faces.len(), 1, "every polyface keeps its face");
                Some(m.vertices[0].location.x)
            }
            _ => None,
        })
        .collect();
    first_x.sort_by(f64::total_cmp);
    assert_eq!(first_x, vec![20.0, 120.0, 220.0]);
}
