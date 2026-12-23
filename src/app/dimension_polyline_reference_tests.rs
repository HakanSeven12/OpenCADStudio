//! An associative dimension on polyline vertices is stored the way the file
//! format names them: an edge (subentity 2) with a one-based marker and its
//! start (0) or end (1), so other programs re-evaluate it in place (#3502).
use super::OpenCADStudio;
use crate::scene::dimension_assoc::ReferenceStatus;
use document::{EntityType, Handle};

fn dimension(from: glam::DVec3, to: glam::DVec3) -> EntityType {
    crate::modules::annotate::linear_dim::linear_dimension_entity(
        from,
        to,
        (from + to) * 0.5 + glam::DVec3::new(0.0, -800.0, 0.0),
        (to - from).normalize(),
        None,
    )
}

#[test]
fn a_dimension_on_polyline_vertices_names_edges() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"PLINE 0,0 6000,0 6000,4500 "}"#);
    let i = app.active_tab;
    let polyline: Handle = app.tabs[i]
        .scene
        .session.document
        .entities()
        .find(|entity| matches!(entity, EntityType::LwPolyline(_)))
        .map(|entity| entity.common().handle)
        .expect("the drawn polyline");
    let first = app.tabs[i].scene.add_entity(dimension(
        glam::DVec3::ZERO,
        glam::DVec3::new(6000.0, 0.0, 0.0),
    ));
    let last = app.tabs[i].scene.add_entity(dimension(
        glam::DVec3::new(6000.0, 0.0, 0.0),
        glam::DVec3::new(6000.0, 4500.0, 0.0),
    ));
    for dim in [first, last] {
        app.tabs[i]
            .scene
            .attach_dimension_association(dim, vec![Some(polyline), Some(polyline)]);
    }
    let stored = |dim: Handle| {
        let association = app.tabs[i]
            .scene
            .session.dimension_association(dim)
            .expect("an association");
        association.references[..2]
            .iter()
            .map(|references| {
                let reference = &references[0];
                (
                    reference.main_subent_type,
                    reference.main_gs_marker,
                    reference.osnap_distance,
                )
            })
            .collect::<Vec<_>>()
    };
    // Vertices 0 and 1 start edges 1 and 2; the open polyline's last vertex
    // ends edge 2.
    assert_eq!(stored(first), vec![(2, 1, 0.0), (2, 2, 0.0)]);
    assert_eq!(stored(last), vec![(2, 2, 0.0), (2, 2, 1.0)]);
    for dim in [first, last] {
        assert!(app.tabs[i]
            .scene
            .dimension_association_status(dim)
            .iter()
            .all(|(_, status)| *status == ReferenceStatus::Resolved));
    }
}

/// The dimension follows its polyline through a move, a second move, one by
/// the length of a side, a turn and a dragged corner, and each undo.
#[test]
fn a_dimension_follows_every_corner_of_a_polyline() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let run = |app: &mut OpenCADStudio, line: &str| {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    };
    run(&mut app, "RECTANG 20,10 30,16");
    run(&mut app, "DIMLINEAR 30,16 20,16 25,20");
    let points = |app: &OpenCADStudio| {
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                EntityType::Dimension(dimension) => match &**dimension {
                    document::entities::Dimension::Linear(linear) => Some(
                        [linear.first_point, linear.second_point]
                            .map(|p| [(p.x * 1e6).round() / 1e6, (p.y * 1e6).round() / 1e6]),
                    ),
                    _ => None,
                },
                _ => None,
            })
            .expect("the dimension")
    };
    let mut expected = vec![points(&app)];
    assert_eq!(expected[0], [[30.0, 16.0], [20.0, 16.0]]);
    for (line, now) in [
        ("MOVE 20,13 \"\" 0,0 5,5", [[35.0, 21.0], [25.0, 21.0]]),
        ("MOVE 25,18 \"\" 0,0 10,0", [[45.0, 21.0], [35.0, 21.0]]),
        ("MOVE 35,18 \"\" 0,0 0,6", [[45.0, 27.0], [35.0, 27.0]]),
        ("ROTATE 35,24 \"\" 35,27 90", [[35.0, 37.0], [35.0, 27.0]]),
    ] {
        run(&mut app, line);
        assert_eq!(points(&app), now, "{line}");
        expected.push(now);
        let dimension = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find(|entity| matches!(entity, EntityType::Dimension(_)))
            .map(|entity| entity.common().handle)
            .unwrap();
        assert!(
            app.tabs[i]
                .scene
                .dimension_association_status(dimension)
                .iter()
                .all(|(_, status)| *status == ReferenceStatus::Resolved),
            "{line}"
        );
    }
    expected.pop();
    while let Some(before) = expected.pop() {
        app.undo_active_tab();
        assert_eq!(points(&app), before);
    }
    app.tabs[i].scene.session.selection_set.selected.clear();
    run(&mut app, "MOVE 20,13 \"\" 0,0 1,0");
    assert_eq!(points(&app), [[31.0, 16.0], [21.0, 16.0]], "after the undos");
}

/// An edge number that never named the measured point is left alone.
#[test]
fn a_dimension_with_a_wrong_edge_number_stays() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for line in ["RECTANG 20,10 30,16", "DIMLINEAR 30,16 20,16 25,20"] {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    for object in app.tabs[i].scene.session.document.objects.values_mut() {
        if let document::objects::ObjectType::Associative(object) = object {
            if let document::objects::AssociativeData::DimensionAssociation(association) = &mut object.data {
                association.references[0][0].main_gs_marker = 2;
            }
        }
    }
    let task = app.run_command_line("MOVE 20,13 \"\" 0,0 5,5");
    app.drive_headless_task(task).unwrap();
    let dimension = app.tabs[i]
        .scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Dimension(dimension) => match &**dimension {
                document::entities::Dimension::Linear(linear) => Some(linear.first_point),
                _ => None,
            },
            _ => None,
        })
        .expect("the dimension");
    assert_eq!((dimension.x, dimension.y), (30.0, 16.0));
}
