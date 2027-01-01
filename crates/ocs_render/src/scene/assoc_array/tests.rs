use super::*;
use document::objects::{AssociativeData, ObjectType};

#[test]
fn saved_array_networks_keep_the_dxf_name_autocad_reads() {
    let mut scene = crate::scene::Scene::new();
    let circle = scene.add_entity(document::EntityType::Circle(
        document::entities::Circle::from_coords(0.0, 0.0, 0.0, 5.0),
    ));
    let spec = AssocArraySpec::Rectangular {
            levels: 1,
            level_spacing: 1.0,
        columns: 3,
        rows: 3,
        column_spacing: 20.0,
        row_spacing: 20.0,
    };
    create_from_spec(&mut scene, &[circle], DVec3::ZERO, &spec).unwrap();
    // Saving rebuilds the networks around the array action.
    scene.sync_native_parametric_graph();

    let names: Vec<_> = scene
        .session.document
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Associative(object)
                if matches!(object.data, AssociativeData::Network(_)) =>
            {
                Some(object.dxf_name.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(names, ["ACDBASSOCNETWORK", "ACDBASSOCNETWORK"]);

    let dxf = document::DxfWriter::new(&scene.session.document)
        .write_to_vec()
        .unwrap();
    let text = String::from_utf8_lossy(&dxf).replace("\r\n", "\n");
    assert!(!text.contains("\n  0\nASSOCNETWORK\n"), "dxf object name");
    assert_eq!(text.matches("\n  0\nACDBASSOCNETWORK\n").count(), 2);
}

fn assert_block_dependency_reactors(document: &Document, insert: Handle) {
    let array = array_of_insert(document, insert).unwrap();
    let action = action(document, array.action).unwrap();
    for (block, read, write, label) in [
        (array.array_block, false, true, "item"),
        (array.source_block, true, false, "source"),
    ] {
        assert!(
            document
                .block_records
                .iter()
                .any(|record| { record.handle == block && record.flags.anonymous }),
            "{label} must be an anonymous BLOCK_RECORD"
        );
        let dependency_handle = action
            .dependencies
            .iter()
            .find_map(|link| {
                let dep = dependency(document, link.dependency)?;
                (dep.dependent_on == block
                    && dep.is_read_dependency == read
                    && dep.is_write_dependency == write)
                    .then_some(link.dependency)
            })
            .expect("array block dependency");
        assert!(
            document.object_reactors(block).contains(&dependency_handle),
            "{label} BLOCK_RECORD must carry its dependency reactor",
        );
    }
}

#[test]
fn rectangular_array_block_records_carry_their_dependency_reactors() {
    let mut scene = crate::scene::Scene::new();
    let source = scene.add_entity(document::EntityType::Circle(
        document::entities::Circle::from_coords(0.0, 0.0, 0.0, 2.0),
    ));
    let spec = AssocArraySpec::Rectangular {
            levels: 1,
            level_spacing: 1.0,
        columns: 2,
        rows: 2,
        column_spacing: 20.0,
        row_spacing: 20.0,
    };
    let insert = create_from_spec(&mut scene, &[source], DVec3::ZERO, &spec).unwrap();
    assert_block_dependency_reactors(&scene.session.document, insert);
}

#[test]
fn path_array_block_records_carry_their_dependency_reactors() {
    for divide in [true, false] {
        let mut scene = crate::scene::Scene::new();
        let source = scene.add_entity(document::EntityType::Circle(
            document::entities::Circle::from_coords(0.0, 0.0, 0.0, 2.0),
        ));
        let path = scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_coords(0.0, 0.0, 0.0, 60.0, 0.0, 0.0),
        ));
        let spec = AssocArraySpec::Path {
            path,
            items: 3,
            spacing: 20.0,
            divide,
            reversed: false,
        };
        let insert = create_from_spec(&mut scene, &[source], DVec3::ZERO, &spec).unwrap();
        assert_block_dependency_reactors(&scene.session.document, insert);
    }
}

#[test]
fn path_array_moved_with_its_path_stays_on_the_path() {
    let mut scene = crate::scene::Scene::new();
    let source = scene.add_entity(document::EntityType::Circle(
        document::entities::Circle::from_coords(0.0, 0.0, 0.0, 2.0),
    ));
    let path = scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_coords(0.0, 0.0, 0.0, 100.0, 0.0, 0.0),
    ));
    let spec = AssocArraySpec::Path {
        path,
        items: 5,
        spacing: 25.0,
        divide: false,
        reversed: false,
    };
    let insert = create_from_spec(&mut scene, &[source], DVec3::ZERO, &spec).unwrap();
    scene.transform_entities(
        &[path, insert],
        &crate::entities::transform::EntityTransform::Translate(DVec3::new(0.0, 20.0, 0.0)),
    );

    let document = &scene.session.document;
    let array = array_of_insert(document, insert).unwrap();
    let Some(EntityType::Insert(reference)) = document.get_entity(insert) else {
        panic!("array reference");
    };
    let to_world = crate::scene::render_graph::insert_transform(document, reference);
    let mut world: Vec<(f64, f64)> = document
        .block_records
        .iter()
        .find(|record| record.handle == array.array_block)
        .unwrap()
        .entity_handles
        .iter()
        .filter_map(|handle| match document.get_entity(*handle) {
            Some(EntityType::Insert(item)) => {
                let p = to_world.apply(item.insert_point);
                Some((p.x, p.y))
            }
            _ => None,
        })
        .collect();
    world.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(world.len(), 5);
    for (index, (x, y)) in world.into_iter().enumerate() {
        assert!((x - 25.0 * index as f64).abs() < 1e-9, "item {index} x {x}");
        assert!(
            (y - 20.0).abs() < 1e-9,
            "item {index} y {y} off the moved path"
        );
    }
}
