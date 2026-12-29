//! A dimension measured in model space stays with the objects its points were
//! snapped to, whichever snap gave the point.
use super::OpenCADStudio;
use crate::command::StepInput;
use crate::entities::transform::EntityTransform;
use crate::scene::dimension_assoc::ReferenceStatus;
use crate::snap::{DimensionAssociationSource, SnapResult, SnapType};
use document::entities::Dimension;
use document::{EntityType, Handle};
use glam::DVec3;

fn drawing(lines: &[&str]) -> (OpenCADStudio, Vec<Handle>) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.dimension_associativity = 2;
    let handles = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .map(|entity| entity.common().handle)
        .collect();
    (app, handles)
}

fn snap(app: &mut OpenCADStudio, on: Handle, other: Option<Handle>, kind: SnapType, at: DVec3) {
    let i = app.active_tab;
    let hit = SnapResult {
        world: at,
        model_point: None,
        screen: iced::Point::ORIGIN,
        snap_type: kind,
        tangent_obj: None,
        deferred: None,
        extension_base: None,
        extension_base2: None,
        extension_origin: None,
        extension_dir: None,
        viewport: None,
        source: Some(DimensionAssociationSource::inferred(on)),
        secondary_source: other.map(DimensionAssociationSource::inferred),
    };
    assert!(app.record_accepted_snap(i, Some(hit), None, at));
    let result = app.tabs[i].active_cmd.as_mut().unwrap().on_point(at);
    app.sync_dimension_snaps(i);
    let _ = app.apply_cmd_result(result);
}

fn dimension(app: &OpenCADStudio) -> &Dimension {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Dimension(dimension) => Some(&**dimension),
            _ => None,
        })
        .expect("the dimension")
}

fn shift(app: &mut OpenCADStudio, handles: &[Handle], by: DVec3) {
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.transform_entities(handles, &EntityTransform::Translate(by));
    let changes: Vec<_> = handles
        .iter()
        .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
        .collect();
    scene.bump_entities(&changes);
}

fn ends(app: &OpenCADStudio) -> [[f64; 2]; 2] {
    let Dimension::Aligned(aligned) = dimension(app) else {
        panic!("aligned")
    };
    [
        [aligned.first_point.x, aligned.first_point.y],
        [aligned.second_point.x, aligned.second_point.y],
    ]
}

fn assert_ends(app: &OpenCADStudio, expected: [[f64; 2]; 2], what: &str) {
    let found = ends(app);
    for (found, expected) in found.iter().flatten().zip(expected.iter().flatten()) {
        assert!((found - expected).abs() < 1e-9, "{what}: {:?}", ends(app));
    }
}

#[test]
fn a_dimension_follows_the_midpoint_and_the_centre_it_was_snapped_to() {
    let (mut app, on) = drawing(&["LINE 0,0 10,0 ", "CIRCLE 50,0 5"]);
    let _ = app.dispatch_command("DIMALIGNED");
    snap(&mut app, on[0], None, SnapType::Midpoint, DVec3::new(5.0, 0.0, 0.0));
    snap(&mut app, on[1], None, SnapType::Center, DVec3::new(50.0, 0.0, 0.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(20.0, 10.0, 0.0)));
    assert_ends(&app, [[5.0, 0.0], [50.0, 0.0]], "as drawn");
    shift(&mut app, &on[..1], DVec3::new(0.0, 7.0, 0.0));
    assert_ends(&app, [[5.0, 7.0], [50.0, 0.0]], "the line moved");
    shift(&mut app, &on[1..], DVec3::new(3.0, 0.0, 0.0));
    assert_ends(&app, [[5.0, 7.0], [53.0, 0.0]], "the circle moved");
}

#[test]
fn a_dimension_follows_a_crossing_and_an_end_point() {
    let (mut app, on) = drawing(&["LINE 0,0 10,0 ", "LINE 4,-5 4,5 ", "LINE 30,0 30,9 "]);
    let _ = app.dispatch_command("DIMALIGNED");
    snap(&mut app, on[0], Some(on[1]), SnapType::Intersection, DVec3::new(4.0, 0.0, 0.0));
    snap(&mut app, on[2], None, SnapType::Endpoint, DVec3::new(30.0, 0.0, 0.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(20.0, 10.0, 0.0)));
    shift(&mut app, &on[1..2], DVec3::new(2.0, 0.0, 0.0));
    assert_ends(&app, [[6.0, 0.0], [30.0, 0.0]], "the crossing line moved");
    shift(&mut app, &on[2..], DVec3::new(5.0, 1.0, 0.0));
    assert_ends(&app, [[6.0, 0.0], [35.0, 1.0]], "the end point moved");
}

#[test]
fn a_dimension_follows_points_and_text() {
    let (mut app, on) = drawing(&["POINT 0,0", "-MTEXT 40,0 60,-10 hello  "]);
    assert_eq!(on.len(), 2);
    let i = app.active_tab;
    let EntityType::MText(text) = app.tabs[i].scene.session.document.get_entity(on[1]).unwrap()
    else {
        panic!("the text")
    };
    let at = DVec3::new(text.insertion_point.x, text.insertion_point.y, 0.0);
    let _ = app.dispatch_command("DIMALIGNED");
    snap(&mut app, on[0], None, SnapType::Node, DVec3::ZERO);
    snap(&mut app, on[1], None, SnapType::Insertion, at);
    let _ = app.feed_command(StepInput::Point(DVec3::new(20.0, 10.0, 0.0)));
    shift(&mut app, &on, DVec3::new(3.0, 4.0, 0.0));
    assert_ends(&app, [[3.0, 4.0], [at.x + 3.0, at.y + 4.0]], "both moved");
}

#[test]
fn a_snap_that_does_not_lead_back_to_the_point_is_not_stored() {
    // A point on the extension of a line is not on the line.
    let (mut app, on) = drawing(&["LINE 0,0 10,0 ", "LINE 30,0 30,9 "]);
    let _ = app.dispatch_command("DIMALIGNED");
    snap(&mut app, on[0], None, SnapType::Extension, DVec3::new(15.0, 0.0, 0.0));
    snap(&mut app, on[1], None, SnapType::Endpoint, DVec3::new(30.0, 0.0, 0.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(20.0, 10.0, 0.0)));
    shift(&mut app, &on, DVec3::new(0.0, 2.0, 0.0));
    assert_ends(&app, [[15.0, 0.0], [30.0, 2.0]], "only the end point follows");
}

#[test]
fn an_angle_given_by_three_points_follows_its_lines() {
    let (mut app, on) = drawing(&["LINE 0,0 10,0 ", "LINE 0,0 0,10 "]);
    let task = app.run_command_line("DIMANGULAR \"\" 0,0 10,0 0,10 5,5");
    app.drive_headless_task(task).unwrap();
    let handle = dimension(&app).base().common.handle;
    let i = app.active_tab;
    let status = app.tabs[i].scene.dimension_association_status(handle);
    assert!(
        status.len() == 3
            && status
                .iter()
                .all(|(_, status)| *status == ReferenceStatus::Resolved),
        "{status:?}"
    );
    shift(&mut app, &on, DVec3::new(20.0, 0.0, 0.0));
    let Dimension::Angular3Pt(angular) = dimension(&app) else {
        panic!("three points")
    };
    assert!((angular.angle_vertex.x - 20.0).abs() < 1e-9);
    assert!((angular.first_point.x - 30.0).abs() < 1e-9);
    assert!((angular.second_point.y - 10.0).abs() < 1e-9);
}

#[test]
fn one_undo_takes_a_snapped_dimension_away() {
    let (mut app, on) = drawing(&["LINE 0,0 10,0 ", "CIRCLE 50,0 5"]);
    let i = app.active_tab;
    let reactors = |app: &OpenCADStudio| {
        on.iter()
            .map(|handle| {
                let document = &app.tabs[i].scene.session.document;
                document.get_entity(*handle).unwrap().common().reactors.len()
            })
            .collect::<Vec<_>>()
    };
    let before = reactors(&app);
    let _ = app.dispatch_command("DIMALIGNED");
    snap(&mut app, on[0], None, SnapType::Midpoint, DVec3::new(5.0, 0.0, 0.0));
    snap(&mut app, on[1], None, SnapType::Center, DVec3::new(50.0, 0.0, 0.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(20.0, 10.0, 0.0)));
    assert_ne!(reactors(&app), before);
    app.undo_active_tab();
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), 2);
    assert_eq!(reactors(&app), before);
}

/// Measures from a corner of `entity` to a fixed point, moves the entity and
/// expects the dimension to come along.
fn follows_the_corner(entity: EntityType, kind: SnapType, at: [f64; 2]) {
    let what = format!("{} at {at:?}", crate::entities::names::ui_name(&entity));
    let (mut app, _) = drawing(&[]);
    let i = app.active_tab;
    let on = app.tabs[i].scene.add_entity(entity);
    let _ = app.dispatch_command("DIMALIGNED");
    snap(&mut app, on, None, kind, DVec3::new(at[0], at[1], 0.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 0.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(20.0, 30.0, 0.0)));
    assert_ends(&app, [at, [100.0, 0.0]], &what);
    shift(&mut app, &[on], DVec3::new(3.0, 4.0, 0.0));
    assert_ends(&app, [[at[0] + 3.0, at[1] + 4.0], [100.0, 0.0]], &what);
}

#[test]
fn a_dimension_follows_the_corners_of_every_flat_shape() {
    use document::entities::{Ellipse, Face3D, MLine, Polyline3D, Solid, Wipeout};
    use document::types::{Vector2, Vector3};
    let v = |x: f64, y: f64| Vector3::new(x, y, 0.0);
    let square = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 5.0), v(0.0, 5.0)];
    let [a, b, c, d] = square;
    let ellipse = Ellipse::from_center_axes(v(0.0, 0.0), v(10.0, 0.0), 0.5);
    for at in [[10.0, 0.0], [0.0, 5.0], [-10.0, 0.0], [0.0, -5.0]] {
        follows_the_corner(EntityType::Ellipse(Box::new(ellipse.clone())), SnapType::Quadrant, at);
    }
    let mut arc = ellipse;
    arc.start_parameter = std::f64::consts::FRAC_PI_4;
    arc.end_parameter = 3.0;
    let half = std::f64::consts::FRAC_1_SQRT_2;
    follows_the_corner(EntityType::Ellipse(Box::new(arc)), SnapType::Endpoint, [10.0 * half, 5.0 * half]);
    let end = SnapType::Endpoint;
    follows_the_corner(EntityType::Polyline3D(Box::new(Polyline3D::from_points(square.into()))), end, [10.0, 5.0]);
    follows_the_corner(EntityType::MLine(Box::new(MLine::from_points(&square))), end, [10.0, 0.0]);
    follows_the_corner(EntityType::Face3D(Box::new(Face3D::new(a, b, c, d))), end, [0.0, 5.0]);
    follows_the_corner(EntityType::Solid(Box::new(Solid::new(a, b, d, c))), end, [10.0, 5.0]);
    follows_the_corner(EntityType::Wipeout(Box::new(Wipeout::from_corners(a, c))), end, [10.0, 5.0]);
    let outline = [Vector2::new(0.0, 0.0), Vector2::new(8.0, 1.0), Vector2::new(3.0, 6.0)];
    follows_the_corner(EntityType::Wipeout(Box::new(Wipeout::polygonal(&outline, 0.0))), end, [3.0, 6.0]);
}

#[test]
fn a_dimension_follows_the_corners_of_a_region() {
    let (app, on) = drawing(&["PLINE 0,0 10,0 A 10,6 L 0,6 C", "REGION ALL \"\""]);
    let i = app.active_tab;
    let region = app.tabs[i].scene.session.document.get_entity(*on.last().unwrap()).unwrap();
    assert!(matches!(region, EntityType::Region(_)), "{region:?}");
    for at in [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]] {
        follows_the_corner(region.clone(), SnapType::Endpoint, at);
    }
}
