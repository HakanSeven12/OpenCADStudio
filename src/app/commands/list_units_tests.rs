//! LIST and DBLIST report points in the current UCS and numbers in the
//! drawing's units, as ID does.

use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand, CmdResult};
use crate::ui::command_line::{CommandLineMsg, EntryKind};
use document::entities::{Arc, Circle, Ellipse, Insert, Line, LwPolyline, MText, Spline, Text};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};

/// A new drawing in architectural units to 1/16" (LUNITS 4, LUPREC 4) and
/// whole decimal degrees (AUNITS 0, AUPREC 0), with a UCS at (12,24,0) turned
/// 90° about Z: its X axis is the world Y axis.
fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.linear_unit_format = 4;
    header.linear_unit_precision = 4;
    header.angular_unit_format = 0;
    header.angular_unit_precision = 0;
    let mut ucs = document::tables::Ucs::new("LIST-test");
    ucs.origin = Vector3::new(12.0, 24.0, 0.0);
    ucs.x_axis = Vector3::new(0.0, 1.0, 0.0);
    ucs.y_axis = Vector3::new(-1.0, 0.0, 0.0);
    app.tabs[i].active_ucs = Some(ucs);
    (app, i)
}

/// A line typed at the command line and ended with Enter, so the drawing's
/// units are in force as they are for the user.
fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

/// The command line output written after entry `from`, without its padding.
fn output_since(app: &OpenCADStudio, from: usize) -> String {
    app.command_line.history[from..]
        .iter()
        .filter(|entry| matches!(entry.kind, EntryKind::Output | EntryKind::Table))
        .flat_map(|entry| entry.text.lines())
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// LIST on the preselected `handle`, and what it wrote.
fn list(app: &mut OpenCADStudio, i: usize, handle: Handle) -> String {
    app.tabs[i].scene.select_entities(&[handle]);
    let from = app.command_line.history.len();
    type_line(app, "LIST");
    output_since(app, from)
}

#[test]
fn list_shows_a_line_in_the_ucs_and_the_drawing_units() {
    let (mut app, i) = app();
    let line = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(12.0, 24.0, 0.0),
            Vector3::new(12.0, 168.0, 0.0),
        )));

    let listed = list(&mut app, i, line);
    assert!(
        listed.contains("Start point: X = 0\" Y = 0\" Z = 0\"\nEnd point: X = 12'-0\" Y = 0\" Z = 0\"\nLength: 12'-0\"\nAngle: 0"),
        "{listed}"
    );

    // ID on the same end gives the same coordinates.
    crate::entities::common::set_unit_context(crate::entities::common::UnitContext::from_header(
        &app.tabs[i].scene.session.document.header,
    ));
    let mut id = crate::modules::draw::inquiry::id::IdCommand::new();
    id.set_working_plane(app.tabs[i].ucs_xform().working_plane());
    let CmdResult::Measurement(id_text) = id.on_point(glam::DVec3::new(12.0, 168.0, 0.0)) else {
        panic!("ID reports a measurement");
    };
    assert_eq!(id_text, "X = 12'-0\",  Y = 0\",  Z = 0\"");

    // DBLIST lists the same way.
    let from = app.command_line.history.len();
    type_line(&mut app, "DBLIST");
    let dblisted = output_since(&app, from);
    assert!(dblisted.contains("End point: X = 12'-0\" Y = 0\" Z = 0\""), "{dblisted}");
}

#[test]
fn list_shows_arc_angles_as_directions_in_the_ucs_and_the_drawing_units() {
    let (mut app, i) = app();
    // World start 90°, end 180°: in the UCS turned 90° they point at 0° and 90°.
    let arc = app.tabs[i].scene.add_entity(EntityType::Arc(Arc {
        center: Vector3::new(12.0, 24.0, 0.0),
        radius: 18.0,
        start_angle: 90f64.to_radians(),
        end_angle: 180f64.to_radians(),
        ..Default::default()
    }));

    let listed = list(&mut app, i, arc);
    assert!(
        listed.contains("Center: X = 0\" Y = 0\" Z = 0\"\nRadius: 1'-6\"\nStart angle: 0\nEnd angle: 90"),
        "{listed}"
    );

    // In grads the angle carries its own mark, and no degree sign follows it.
    app.tabs[i]
        .scene
        .session
        .document
        .header
        .angular_unit_format = 2;
    let listed = list(&mut app, i, arc);
    assert!(listed.contains("Start angle: 0g\nEnd angle: 100g"), "{listed}");
    assert!(!listed.contains('°'), "{listed}");

    // With 0° to the north, the directions count from the UCS Y axis.
    let header = &mut app.tabs[i].scene.session.document.header;
    header.angular_unit_format = 0;
    header.angle_base = 90f64.to_radians();
    let listed = list(&mut app, i, arc);
    assert!(listed.contains("Start angle: 270\nEnd angle: 0"), "{listed}");
}

#[test]
fn list_turns_points_stored_in_object_coordinates_into_the_ucs() {
    let (mut app, i) = app();
    // A normal of -Z: the object X axis is the world -X axis, its Y axis the
    // world Y axis, so object (-12,24) is world (12,24), the UCS origin.
    let down = Vector3::new(0.0, 0.0, -1.0);
    let mut polyline =
        LwPolyline::from_points(vec![Vector2::new(-12.0, 24.0), Vector2::new(-12.0, 168.0)]);
    polyline.normal = down;
    let polyline = app.tabs[i]
        .scene
        .add_entity(EntityType::LwPolyline(polyline));
    let listed = list(&mut app, i, polyline);
    assert!(
        listed.contains("1: X = 0\" Y = 0\" Z = 0\"\n2: X = 12'-0\" Y = 0\" Z = 0\""),
        "{listed}"
    );

    // Object 0° points along world -X (UCS 90°), object 90° along world +Y
    // (UCS 0°).
    let arc = app.tabs[i].scene.add_entity(EntityType::Arc(Arc {
        center: Vector3::new(-12.0, 24.0, 0.0),
        radius: 18.0,
        start_angle: 0.0,
        end_angle: 90f64.to_radians(),
        normal: down,
        ..Default::default()
    }));
    let listed = list(&mut app, i, arc);
    assert!(
        listed.contains("Center: X = 0\" Y = 0\" Z = 0\"\nRadius: 1'-6\"\nStart angle: 90\nEnd angle: 0"),
        "{listed}"
    );
}

#[test]
fn list_writes_each_kind_of_object_in_the_ucs_and_the_drawing_units() {
    let (mut app, i) = app();
    // World (12,60,0) is 3'-0" along the UCS X axis.
    let at = Vector3::new(12.0, 60.0, 0.0);
    let cases: Vec<(EntityType, &str)> = vec![
        (
            EntityType::Circle(Circle {
                center: Vector3::new(12.0, 24.0, 0.0),
                radius: 6.0,
                ..Default::default()
            }),
            "Center: X = 0\" Y = 0\" Z = 0\"\nRadius: 6\"\nArea: 113.0973",
        ),
        (
            EntityType::Text(Box::new(Text::with_value("T", at).with_height(3.0))),
            "Contents: T\nHeight: 3\"\nPosition: X = 3'-0\" Y = 0\" Z = 0\"",
        ),
        (
            EntityType::MText(Box::new(MText::with_value("M", at).with_height(3.0))),
            "Contents: M\nHeight: 3\"\nPosition: X = 3'-0\" Y = 0\" Z = 0\"",
        ),
        // A rotation of 90° in the world is 0° in the UCS turned 90°.
        (
            EntityType::Insert(
                Box::new(Insert::new("B", Vector3::new(12.0, 24.0, 0.0))
                    .with_scale(2.0, 1.0, 1.0)
                    .with_rotation(90f64.to_radians())),
            ),
            "Block: B\nPosition: X = 0\" Y = 0\" Z = 0\"\nScale: X = 2.0000 Y = 1.0000 Z = 1.0000\nRotation: 0",
        ),
        (
            EntityType::Ellipse(Box::new(Ellipse {
                center: at,
                major_axis: Vector3::new(12.0, 0.0, 0.0),
                minor_axis_ratio: 0.5,
                ..Default::default()
            })),
            "Center: X = 3'-0\" Y = 0\" Z = 0\"\nMajor radius: 1'-0\"\nRadius ratio: 0.5000",
        ),
        (EntityType::Spline(Box::new(Spline::new())), "Number of control points: 0"),
    ];
    for (entity, expected) in cases {
        let handle = app.tabs[i].scene.add_entity(entity);
        let listed = list(&mut app, i, handle);
        assert!(
            listed.contains(expected),
            "expected {expected:?} in {listed}"
        );
    }
}
