use crate::app::OpenCADStudio;
use crate::command::{CadCommand, CmdResult};
use glam::DVec3;

#[test]
fn quick_reads_the_edges_it_reaches_and_a_click_measures_the_area() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("RECTANG 0,0 10,4");
    let scene = &app.tabs[app.active_tab].scene;
    let mut command = crate::modules::draw::inquiry::measuregeom::MeasureGeomCommand::new();
    let _ = command.on_text_input("Q");
    let cursor = DVec3::new(3.0, 1.0, 0.0);
    let wires = command.object_point_pick().map_or(vec![], |c| c.object_pick_hover_previews(scene, cursor));
    let plain = |s: String| s.replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(
        command
            .live_readout()
            .and_then(|c| c.measurement_readout(cursor)),
        None,
        "the values sit beside their lines, not in a box"
    );
    assert!(wires.len() >= 4);
    let CmdResult::ReportMeasurement(area) = command.on_point(cursor) else {
        panic!("expected the area");
    };
    let area = plain(area);
    assert!(
        area.contains("Area = 40") && area.contains("Perimeter = 28"),
        "{area}"
    );
}

use crate::command::{MeasurementAngle, MeasurementLabel};
use crate::entities::common::{unit_context, with_unit_context, UnitContext};
use crate::modules::draw::inquiry::measuregeom::MeasureGeomCommand;
use crate::scene::model::wire_model::WireModel;
use document::entities::{Arc, Circle, Ellipse, Line, LwPolyline, LwVertex, Spline};
use document::types::{Vector2, Vector3};
use document::EntityType;

fn decimal() -> UnitContext {
    UnitContext {
        lunits: 2,
        luprec: 4,
        dimzin: 0,
        ..unit_context()
    }
}

fn line(a: (f64, f64), b: (f64, f64)) -> EntityType {
    EntityType::Line(Line::from_points(
        Vector3::new(a.0, a.1, 0.0),
        Vector3::new(b.0, b.1, 0.0),
    ))
}

fn polyline(points: &[(f64, f64, f64)]) -> EntityType {
    let mut polyline = LwPolyline::new();
    polyline.is_closed = true;
    polyline.vertices = points
        .iter()
        .map(|&(x, y, bulge)| {
            let mut vertex = LwVertex::new(Vector2::new(x, y));
            vertex.bulge = bulge;
            vertex
        })
        .collect();
    EntityType::LwPolyline(polyline)
}

fn rectangle(x: f64, y: f64, w: f64, h: f64) -> EntityType {
    polyline(&[
        (x, y, 0.0),
        (x + w, y, 0.0),
        (x + w, y + h, 0.0),
        (x, y + h, 0.0),
    ])
}

/// Quick after the cursor moved to `cursor` over `entities`.
fn hover(
    entities: Vec<EntityType>,
    units: UnitContext,
    cursor: DVec3,
) -> (MeasureGeomCommand, Vec<WireModel>) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for entity in entities {
        app.tabs[i].scene.add_entity(entity);
    }
    let mut command = MeasureGeomCommand::new();
    let _ = command.on_text_input("Q");
    let wires = with_unit_context(units, || {
        command
            .object_point_pick()
            .unwrap()
            .object_pick_hover_previews(&app.tabs[i].scene, cursor)
    });
    (command, wires)
}

fn labels(command: &MeasureGeomCommand) -> Vec<MeasurementLabel> {
    command.live_readout().unwrap().measurement_labels()
}

fn texts(command: &MeasureGeomCommand) -> Vec<String> {
    labels(command)
        .into_iter()
        .map(|label| label.text)
        .collect()
}

fn assert_line(label: &MeasurementLabel, a: (f64, f64), b: (f64, f64)) {
    let (a, b) = (DVec3::new(a.0, a.1, 0.0), DVec3::new(b.0, b.1, 0.0));
    let near = |p: DVec3, q: DVec3| p.distance(q) < 1e-6;
    let [p, q] = label.line;
    assert!(
        near(p, a) && near(q, b) || near(p, b) && near(q, a),
        "{label:?} is not on {a}-{b}"
    );
}

fn angles(command: &MeasureGeomCommand) -> Vec<MeasurementAngle> {
    command.live_readout().unwrap().measurement_angles()
}

/// Where straight edges of `entities` end.
fn edge_ends(entities: &[EntityType]) -> Vec<DVec3> {
    entities
        .iter()
        .flat_map(|entity| match entity {
            EntityType::Line(line) => vec![line.start, line.end],
            EntityType::LwPolyline(polyline) => polyline
                .vertices
                .iter()
                .map(|v| Vector3::new(v.location.x, v.location.y, 0.0))
                .collect(),
            _ => vec![],
        })
        .map(|p| DVec3::new(p.x, p.y, p.z))
        .collect()
}

/// The angles at the corners of the drawing at `cursor`, with their texts,
/// in order of x, then y. A right angle reads "square".
fn corners(
    entities: Vec<EntityType>,
    units: UnitContext,
    cursor: (f64, f64),
) -> Vec<(f64, f64, String)> {
    let ends = edge_ends(&entities);
    let (command, _) = hover(entities, units, DVec3::new(cursor.0, cursor.1, 0.0));
    let round = |v: f64| (v * 1e4).round() / 1e4;
    let mut corners: Vec<_> = angles(&command)
        .into_iter()
        .filter(|angle| ends.iter().any(|end| end.distance(angle.corner) < 1e-3))
        .map(|angle| {
            let text = angle.text.unwrap_or_else(|| "square".into());
            (round(angle.corner.x), round(angle.corner.y), text)
        })
        .collect();
    corners.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    corners
}

fn at(x: f64, y: f64, text: &str) -> (f64, f64, String) {
    (x, y, text.into())
}

#[test]
fn quick_marks_each_right_angle_once() {
    for (x, y) in [(0.0, 0.0), (500_000.0, 4_500_000.0)] {
        let shown = corners(
            vec![rectangle(x, y, 10.0, 4.0)],
            decimal(),
            (x + 3.0, y + 1.0),
        );
        assert_eq!(
            shown,
            [(x, y), (x, y + 4.0), (x + 10.0, y), (x + 10.0, y + 4.0)]
                .map(|(x, y)| at(x, y, "square"))
        );
    }
}

#[test]
fn quick_shows_the_angles_of_slanted_edges() {
    // Both slanted sides rise at 45 degrees.
    let shape = [(0.0, 0.0), (10.0, 0.0), (14.0, 4.0), (4.0, 4.0)];
    let expected = [
        at(0.0, 0.0, "45°"),
        at(4.0, 4.0, "135°"),
        at(10.0, 0.0, "135°"),
        at(14.0, 4.0, "45°"),
    ];
    let units = || UnitContext {
        aunits: 0,
        auprec: 0,
        ..decimal()
    };
    let joined = polyline(&shape.map(|(x, y)| (x, y, 0.0)));
    assert_eq!(corners(vec![joined], units(), (7.0, 2.0)), expected);
    let apart = (0..4).map(|i| line(shape[i], shape[(i + 1) % 4])).collect();
    assert_eq!(corners(apart, units(), (7.0, 2.0)), expected);
}

#[test]
fn quick_angles_use_the_angle_units_of_the_drawing() {
    for (aunits, auprec, expected) in [
        (0, 2, "45.00°"),
        (1, 2, "45d0'"),
        (2, 1, "50.0g"),
        (3, 3, "0.785r"),
        // A bearing is the direction of one line, not an angle between two.
        (4, 2, "45d0'"),
    ] {
        let units = UnitContext {
            aunits,
            auprec,
            ..decimal()
        };
        let corner = vec![
            line((0.0, 0.0), (10.0, 0.0)),
            line((0.0, 0.0), (10.0, 10.0)),
        ];
        let (mut command, _) = hover(corner, units, DVec3::new(6.0, 2.0, 0.0));
        assert_eq!(
            angles(&command)[0].text.as_deref(),
            Some(expected),
            "AUNITS {aunits}"
        );
        let CmdResult::ReportMessage(printed) = command.on_point(DVec3::new(6.0, 2.0, 0.0))
        else {
            panic!("expected the values");
        };
        let printed = printed.replace(['\u{2068}', '\u{2069}'], "");
        assert!(
            printed
                .lines()
                .any(|line| line == format!("Angle = {expected}")),
            "AUNITS {aunits}: {printed}"
        );
    }
}

#[test]
fn quick_shows_the_angle_on_the_side_of_the_cursor() {
    // The base ends in the middle of a slanted line.
    let entities = || {
        vec![
            line((0.0, 0.0), (10.0, 0.0)),
            line((-3.0, -3.0), (3.0, 3.0)),
        ]
    };
    assert_eq!(
        corners(entities(), decimal(), (5.0, 1.0)),
        [at(0.0, 0.0, "45°")]
    );
    assert_eq!(
        corners(entities(), decimal(), (5.0, -1.0)),
        [at(0.0, 0.0, "135°")]
    );
}

#[test]
fn quick_shows_the_nearest_of_several_edges_at_a_corner() {
    let entities = vec![
        line((0.0, 0.0), (10.0, 0.0)),
        line((0.0, 0.0), (0.0, 0.5)),
        line((0.0, 0.0), (0.5, 0.5)),
        line((0.0, 0.0), (0.5, -0.1)),
    ];
    assert_eq!(
        corners(entities, decimal(), (5.0, 1.0)),
        [at(0.0, 0.0, "45°")]
    );
}

#[test]
fn quick_shows_no_angle_where_an_edge_goes_straight_on() {
    let straight = vec![
        line((0.0, 0.0), (5.0, 0.0)),
        line((5.0, 0.0), (10.0, 0.0)),
        // The same line again, and one that only comes near.
        line((0.0, 0.0), (5.0, 0.0)),
        line((0.0, 0.01), (0.0, 5.0)),
    ];
    assert_eq!(corners(straight, decimal(), (2.0, 1.0)), []);
}

#[test]
fn quick_shows_no_angle_with_a_curve_or_an_edge_that_leaves_the_plane() {
    let rising = Line::from_points(Vector3::ZERO, Vector3::new(0.0, 5.0, 5.0));
    let half_disc = polyline(&[(0.0, 0.0, 0.0), (4.0, 0.0, 1.0)]);
    assert_eq!(corners(vec![half_disc], decimal(), (2.0, 1.0)), []);
    let entities = vec![line((0.0, 0.0), (10.0, 0.0)), EntityType::Line(rising)];
    assert_eq!(corners(entities, decimal(), (5.0, 1.0)), []);
}

#[test]
fn quick_shows_no_angle_between_an_edge_and_the_chord_of_an_arc() {
    // The side from (4,0) to (4,4) is an arc.
    let shape = polyline(&[(0.0, 0.0, 0.0), (4.0, 0.0, 1.0), (4.0, 4.0, 0.0)]);
    let units = UnitContext {
        aunits: 0,
        auprec: 0,
        ..decimal()
    };
    assert_eq!(
        corners(vec![shape], units, (3.0, 1.0)),
        [at(0.0, 0.0, "45°")]
    );
}

#[test]
fn quick_angles_ignore_a_gap_too_small_to_see() {
    // From the corner to the near end of the second line is straight up.
    let entities = vec![
        line((0.0, 0.0), (10.0, 0.0)),
        line((0.0, 1e-6), (-5.0, 5.0)),
    ];
    let units = UnitContext {
        aunits: 0,
        auprec: 0,
        ..decimal()
    };
    assert_eq!(corners(entities, units, (5.0, 1.0)), [at(0.0, 0.0, "135°")]);
}

/// Checks the squares where a measuring line meets an edge: each its place,
/// a point along the measuring line and one along the edge.
fn assert_feet(
    name: &str,
    entities: Vec<EntityType>,
    cursor: (f64, f64),
    expected: &[[(f64, f64); 3]],
) {
    let ends = edge_ends(&entities);
    let (command, _) = hover(entities, decimal(), DVec3::new(cursor.0, cursor.1, 0.0));
    let feet: Vec<_> = angles(&command)
        .into_iter()
        .filter(|angle| ends.iter().all(|end| end.distance(angle.corner) > 1e-3))
        .collect();
    assert_eq!(feet.len(), expected.len(), "{name}: {feet:?}");
    for points in expected {
        let [foot, line, edge] = points.map(|(x, y)| DVec3::new(x, y, 0.0));
        assert!(
            feet.iter().any(|angle| angle.text.is_none()
                && angle.corner.distance(foot) < 1e-9
                && angle.ends[0].distance(line) < 1e-9
                && angle.ends[1].distance(edge) < 1e-9),
            "{name}: no square at {foot} in {feet:?}"
        );
    }
}

#[test]
fn quick_marks_where_a_measuring_line_is_square_to_an_edge() {
    // On the longer side of the edge, where there is room.
    assert_feet(
        "rectangle",
        vec![rectangle(0.0, 0.0, 10.0, 4.0)],
        (3.0, 1.0),
        &[
            [(0.0, 1.0), (10.0, 1.0), (0.0, 4.0)],
            [(10.0, 1.0), (0.0, 1.0), (10.0, 4.0)],
            [(3.0, 0.0), (3.0, 4.0), (10.0, 0.0)],
            [(3.0, 4.0), (3.0, 0.0), (10.0, 4.0)],
        ],
    );
    assert_feet(
        "one line",
        vec![line((0.0, 0.0), (10.0, 0.0))],
        (6.0, 2.0),
        &[[(6.0, 0.0), (6.0, 2.0), (0.0, 0.0)]],
    );
}

#[test]
fn quick_marks_both_ends_of_the_distance_across_parallel_edges() {
    let slanted = vec![
        line((0.0, 0.0), (10.0, 10.0)),
        line((4.0, 0.0), (14.0, 10.0)),
    ];
    assert_feet(
        "slanted",
        slanted,
        (5.0, 3.0),
        &[
            [(4.0, 4.0), (6.0, 2.0), (10.0, 10.0)],
            [(6.0, 2.0), (4.0, 4.0), (14.0, 10.0)],
        ],
    );
    // The distance across is measured beyond the ends of both edges.
    let short = vec![line((0.0, 0.0), (4.0, 4.0)), line((10.0, 0.0), (14.0, 4.0))];
    assert_feet("beyond the ends", short, (7.0, 2.0), &[]);
}

#[test]
fn quick_does_not_mark_a_curve_and_prints_no_marks() {
    let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 5.0));
    assert_feet("circle", vec![circle], (0.0, 0.0), &[]);
    let open = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (8.0, 5.0))];
    let cursor = DVec3::new(3.0, 1.0, 0.0);
    let (mut command, _) = hover(open, decimal(), cursor);
    assert_eq!(angles(&command).len(), 2);
    let CmdResult::ReportMessage(text) = command.on_point(cursor) else {
        panic!("expected the values");
    };
    assert!(!text.contains("Angle"), "{text}");
}

#[test]
fn quick_angles_go_when_the_cursor_leaves_the_geometry() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(rectangle(0.0, 0.0, 10.0, 4.0));
    let mut command = MeasureGeomCommand::new();
    let _ = command.on_text_input("Q");
    let move_to = |x: f64, y: f64| {
        let _ = command
            .object_point_pick()
            .unwrap()
            .object_pick_hover_previews(&app.tabs[i].scene, DVec3::new(x, y, 0.0));
        angles(&command).len()
    };
    assert_eq!(move_to(3.0, 1.0), 8);
    assert_eq!(move_to(30.0, 30.0), 0);
}

fn assert_rectangle_labels(x: f64, y: f64) {
    let cursor = DVec3::new(x + 3.0, y + 1.0, 0.0);
    let (command, _) = hover(vec![rectangle(x, y, 10.0, 4.0)], decimal(), cursor);
    let labels = labels(&command);
    assert_eq!(texts(&command), ["10.0000", "4.0000", "10.0000", "4.0000"]);
    assert_line(&labels[0], (x + 3.0, y + 1.0), (x + 10.0, y + 1.0));
    assert_line(&labels[1], (x + 3.0, y + 1.0), (x + 3.0, y + 4.0));
    assert_line(&labels[2], (x, y), (x + 10.0, y));
    assert_line(&labels[3], (x, y), (x, y + 4.0));
    assert_eq!([labels[0].away_from, labels[1].away_from], [None; 2]);
    assert_eq!(
        [labels[2].away_from, labels[3].away_from],
        [Some(cursor); 2]
    );
}

#[test]
fn quick_labels_each_value_on_its_line() {
    assert_rectangle_labels(0.0, 0.0);
}

#[test]
fn quick_labels_are_exact_at_survey_coordinates() {
    assert_rectangle_labels(500_000.0, 4_500_000.0);
}

#[test]
fn quick_labels_a_parallel_distance_once() {
    let slanted = vec![
        line((0.0, 0.0), (10.0, 10.0)),
        line((4.0, 0.0), (14.0, 10.0)),
    ];
    let (command, _) = hover(slanted, decimal(), DVec3::new(5.0, 3.0, 0.0));
    assert_eq!(texts(&command), ["4.0000", "4.0000", "2.8284", "14.1421"]);
    assert_line(&labels(&command)[2], (4.0, 4.0), (6.0, 2.0));
}

#[test]
fn quick_labels_a_radius_with_r() {
    let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 5.0));
    let (command, _) = hover(vec![circle], decimal(), DVec3::new(1.0, 2.0, 0.0));
    let radii: Vec<_> = labels(&command)
        .into_iter()
        .filter(|label| label.text.starts_with('R'))
        .collect();
    assert_eq!(radii.len(), 1, "{radii:?}");
    assert_eq!(radii[0].text, "R5.0000");
    assert_eq!(radii[0].line[0], DVec3::ZERO);
    assert!((radii[0].line[1].length() - 5.0).abs() < 1e-9, "{radii:?}");
}

#[test]
fn quick_labels_a_polyline_arc_with_a_radius_line() {
    // The flat side (0,0)-(4,0), then a half circle over it.
    let half_disc = polyline(&[(0.0, 0.0, 0.0), (4.0, 0.0, 1.0)]);
    let (command, wires) = hover(vec![half_disc], decimal(), DVec3::new(2.0, 1.0, 0.0));
    let labels = labels(&command);
    let radius = labels
        .iter()
        .find(|label| label.text == "R2.0000")
        .unwrap_or_else(|| panic!("{labels:?}"));
    assert!(radius.line[0].distance(DVec3::new(2.0, 0.0, 0.0)) < 1e-9);
    assert!((radius.line[0].distance(radius.line[1]) - 2.0).abs() < 1e-9);
    assert!(labels
        .iter()
        .any(|label| label.text == "4.0000" && label.away_from.is_some()));
    assert!(wires.iter().any(|wire| wire.points.len() == 2
        && wire.point_world(0, 0.0).distance(radius.line[0]) < 1e-6
        && wire.point_world(1, 0.0).distance(radius.line[1]) < 1e-6));
}

#[test]
fn quick_labels_a_polyline_arc_from_its_own_centre() {
    // From (0,0) to (4,0), radius 2.5: below, above, and more than a half
    // circle below.
    for (bulge, y) in [(0.5, 1.5), (-0.5, -1.5), (2.0, -1.5)] {
        let shape = polyline(&[
            (0.0, 0.0, bulge),
            (4.0, 0.0, 0.0),
            (4.0, 10.0, 0.0),
            (0.0, 10.0, 0.0),
        ]);
        let (command, _) = hover(vec![shape], decimal(), DVec3::new(2.0, 5.0, 0.0));
        let labels = labels(&command);
        let radius = labels
            .iter()
            .find(|label| label.text == "R2.5000")
            .unwrap_or_else(|| panic!("bulge {bulge}: {labels:?}"));
        assert!(
            radius.line[0].distance(DVec3::new(2.0, y, 0.0)) < 1e-9,
            "bulge {bulge}: {radius:?}"
        );
    }
}

/// Checks the horizontal and vertical distances Quick shows at `cursor`.
fn assert_distances(name: &str, entity: EntityType, cursor: (f64, f64), expected: [&str; 2]) {
    let (command, _) = hover(vec![entity], decimal(), DVec3::new(cursor.0, cursor.1, 0.0));
    let texts = texts(&command);
    assert!(
        texts.starts_with(&expected.map(String::from)),
        "{name}: {texts:?}"
    );
}

#[test]
fn quick_measures_to_the_true_curve_not_its_drawn_segments() {
    let circle = |x, y, z| EntityType::Circle(Circle::from_coords(x, y, z, 25.0));
    let chords = ["45.8258", "48.9898"];
    assert_distances("circle", circle(0.0, 0.0, 0.0), (-5.0, 10.0), chords);
    assert_distances(
        "raised circle",
        circle(0.0, 0.0, 100.0),
        (-5.0, 10.0),
        chords,
    );
    let (x, y) = (500_000.0, 4_500_000.0);
    assert_distances("far circle", circle(x, y, 0.0), (x - 5.0, y + 10.0), chords);

    // Three quarters of the circle, without its lower right.
    let arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, 0.0, 1.5 * std::f64::consts::PI);
    assert_distances("arc", EntityType::Arc(arc), (-5.0, 10.0), chords);

    // The same arc mirrored: its plane faces down.
    let mut arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, 0.0, 1.5 * std::f64::consts::PI);
    arc.normal = Vector3::new(0.0, 0.0, -1.0);
    assert_distances("mirrored arc", EntityType::Arc(arc), (5.0, 10.0), chords);

    let half_disc = polyline(&[(0.0, 0.0, 0.0), (40.0, 0.0, 1.0)]);
    assert_distances(
        "polyline arc",
        half_disc,
        (15.0, 10.0),
        ["34.6410", "19.3649"],
    );

    let ellipse = Ellipse::from_center_axes(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0), 0.5);
    assert_distances(
        "ellipse",
        EntityType::Ellipse(Box::new(ellipse)),
        (6.0, 3.0),
        ["16.0000", "8.0000"],
    );

    // y = x(10 - x) / 5
    let parabola = Spline::from_control_points(
        2,
        [(0.0, 0.0), (5.0, 10.0), (10.0, 0.0)]
            .map(|(x, y)| Vector3::new(x, y, 0.0))
            .to_vec(),
    );
    assert_distances(
        "spline",
        EntityType::Spline(Box::new(parabola)),
        (3.0, 3.2),
        ["6.0000", "1.0000"],
    );
}

#[test]
fn quick_measures_from_between_a_curve_and_its_drawn_segment() {
    let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 25.0));
    // Inside the circle, outside the 48 segments that draw it.
    let angle = (360.0_f64 / 96.0).to_radians();
    let cursor = (24.97 * angle.cos(), 24.97 * angle.sin());
    assert_distances("sliver", circle, cursor, ["49.8932", "4.0822"]);
}

#[test]
fn quick_measures_to_the_nearest_of_several_splines() {
    // y = x(10 - x) / 5, raised by each of these.
    let raised = |by: f64| {
        let points = [(0.0, by), (5.0, 10.0 + by), (10.0, by)];
        EntityType::Spline(Box::new(Spline::from_control_points(
            2,
            points.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec(),
        )))
    };
    let splines = [3.0, 0.0, -1.0, 1.0, -4.0].map(raised).to_vec();
    // At x = 3 they pass y = 7.2, 4.2, 3.2, 5.2 and 0.2.
    let (command, _) = hover(splines, decimal(), DVec3::new(3.0, 4.0, 0.0));
    assert_eq!(texts(&command)[1], "1.0000", "from y = 3.2 to y = 4.2");
}

#[test]
fn quick_measures_to_the_nearest_object_on_each_side() {
    // y = x(10 - x) / 5, which passes y = 4.2 at x = 3.
    let spline = || {
        let points = [(0.0, 0.0), (5.0, 10.0), (10.0, 0.0)];
        EntityType::Spline(Box::new(Spline::from_control_points(
            2,
            points.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec(),
        )))
    };
    let level = |y: f64| line((-20.0, y), (30.0, y));
    let near_and_far = [
        vec![level(8.0), level(9.0), level(-1.0), level(-2.0)],
        vec![level(9.0), level(8.0), level(-2.0), level(-1.0)],
    ];
    for entities in near_and_far {
        let (command, _) = hover(entities, decimal(), DVec3::new(3.0, 1.0, 0.0));
        assert_eq!(texts(&command)[0], "9.0000", "from y = -1 to y = 8");
    }
    for entities in [vec![level(8.0), spline()], vec![spline(), level(8.0)]] {
        let (command, _) = hover(entities, decimal(), DVec3::new(3.0, 1.0, 0.0));
        let texts = texts(&command);
        assert!(texts.contains(&"3.2000".into()), "up to y = 4.2: {texts:?}");
    }
}

#[test]
fn quick_measures_to_polylines_of_arcs_only() {
    let points = [(0.0, 0.0), (40.0, 0.0)];
    let expected = ["34.6410", "38.7298"];
    let circle = polyline(&points.map(|(x, y)| (x, y, 1.0)));
    assert_distances("polyline", circle, (15.0, 10.0), expected);

    let mut old = document::entities::Polyline2D::new();
    for (x, y) in points {
        let mut vertex = document::entities::Vertex2D::new(Vector3::new(x, y, 0.0));
        vertex.bulge = 1.0;
        old.add_vertex(vertex);
    }
    old.close();
    let old = EntityType::Polyline2D(Box::new(old));
    assert_distances("2D polyline", old, (15.0, 10.0), expected);
}

#[test]
fn quick_reaches_the_top_of_an_arc_above_its_drawn_segments() {
    let (from, to) = (88.0_f64.to_radians(), 178.0_f64.to_radians());
    let arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, from, to);
    let cursor = DVec3::new(-100.0, 24.9999, 0.0);
    let (command, _) = hover(vec![EntityType::Arc(arc)], decimal(), cursor);
    assert_eq!(texts(&command)[0], "99.9293");
}

#[test]
fn quick_measures_to_a_circle_seen_from_the_side() {
    let mut circle = Circle::from_coords(0.0, 0.0, 0.0, 5.0);
    circle.normal = Vector3::new(0.0, 1.0, 0.0);
    let (command, _) = hover(
        vec![EntityType::Circle(circle)],
        decimal(),
        DVec3::new(1.0, -3.0, 0.0),
    );
    assert_eq!(texts(&command), ["3.0000"]);
}

#[test]
fn quick_does_not_measure_to_the_missing_part_of_an_arc() {
    let arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, 0.0, 1.5 * std::f64::consts::PI);
    let (command, _) = hover(
        vec![EntityType::Arc(arc)],
        decimal(),
        DVec3::new(5.0, -10.0, 0.0),
    );
    // Left and up only: the arc has nothing right of or below the cursor.
    assert_eq!(texts(&command), ["27.9129", "34.4949", "R25.0000"]);
}

#[test]
fn quick_knows_a_shallow_polyline_arc_from_the_edges_around_it() {
    let shape = || {
        polyline(&[
            (0.0, 0.0, 0.02),
            (30.0, 3.0, 0.0),
            (29.6, 7.0, 0.0),
            (-0.4, 4.0, 0.0),
        ])
    };
    // Only the line down from the cursor reaches the arc.
    for step in 0..60 {
        let x = 2.03 + 0.43 * f64::from(step);
        let (command, _) = hover(vec![shape()], decimal(), DVec3::new(x, 3.5, 0.0));
        let texts = texts(&command);
        assert!(
            texts.iter().any(|t| t.starts_with("R377.0")),
            "x {x}: {texts:?}"
        );
    }
}

#[test]
fn quick_draws_the_full_radius_of_an_object_at_another_elevation() {
    let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 100.0, 5.0));
    let (command, _) = hover(vec![circle], decimal(), DVec3::new(1.0, 2.0, 0.0));
    let radius = labels(&command)
        .into_iter()
        .find(|label| label.text == "R5.0000")
        .expect("the radius");
    let run = radius.line[1] - radius.line[0];
    assert!(
        (run.x.hypot(run.y) - 5.0).abs() < 1e-9 && run.z == 0.0,
        "{radius:?}"
    );
}

#[test]
fn quick_labels_follow_the_drawing_units() {
    let units = UnitContext {
        lunits: 4,
        ..decimal()
    };
    let (command, _) = hover(
        vec![rectangle(0.0, 0.0, 12.0, 6.0)],
        units,
        DVec3::new(3.0, 1.0, 0.0),
    );
    assert_eq!(texts(&command), ["1'-0\"", "6\"", "1'-0\"", "6\""]);
    let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 6.0));
    let (command, _) = hover(vec![circle], units, DVec3::new(1.0, 2.0, 0.0));
    assert!(texts(&command).contains(&"R6\"".to_string()));
}

#[test]
fn a_quick_click_on_no_area_prints_every_place_and_shows_no_box() {
    let open = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (8.0, 5.0))];
    let units = UnitContext {
        dimzin: 8,
        ..decimal()
    };
    let (mut command, _) = hover(open, units, DVec3::new(3.0, 1.0, 0.0));
    assert_eq!(texts(&command), ["5.0000", "10.0000", "8.0000"]);
    let CmdResult::ReportMessage(text) = command.on_point(DVec3::new(3.0, 1.0, 0.0)) else {
        panic!("a click on no area prints without a box");
    };
    let text = text.replace(['\u{2068}', '\u{2069}'], "");
    assert!(text.contains("Length = 10.0000"), "{text}");
}

#[test]
fn quick_labels_go_after_an_area_click_and_when_the_option_changes() {
    let cursor = DVec3::new(3.0, 1.0, 0.0);
    let square = || vec![rectangle(0.0, 0.0, 10.0, 4.0)];
    let (mut command, _) = hover(square(), decimal(), cursor);
    assert_eq!((labels(&command).len(), angles(&command).len()), (4, 8));
    let _ = command.on_text_input("D");
    assert_eq!(labels(&command), []);
    assert_eq!(angles(&command), []);
    let (mut command, _) = hover(square(), decimal(), cursor);
    assert!(matches!(
        command.on_point(cursor),
        CmdResult::ReportMeasurement(_)
    ));
    assert_eq!(labels(&command), [], "the click clears their lines");
    assert_eq!(angles(&command), []);
}

const HALF_TURN: f64 = std::f64::consts::PI;

fn circle(x: f64, y: f64, radius: f64) -> EntityType {
    EntityType::Circle(Circle::from_coords(x, y, 0.0, radius))
}

/// y = x(10 - x) / 5, from (0,0) to (10,0).
fn parabola() -> EntityType {
    let points = [(0.0, 0.0), (5.0, 10.0), (10.0, 0.0)];
    EntityType::Spline(Box::new(Spline::from_control_points(
        2,
        points.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec(),
    )))
}

/// A drawing with each block of `blocks`, and `entities` in it.
fn drawing(blocks: Vec<(&str, Vec<EntityType>)>, entities: Vec<EntityType>) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for (name, members) in blocks {
        app.tabs[i]
            .scene
            .define_block_raw(name, Vector3::ZERO, members);
    }
    for entity in entities {
        app.tabs[i].scene.add_entity(entity);
    }
    app
}

/// `block` placed at (`x`, `y`), scaled and turned.
fn insert(block: &str, x: f64, y: f64, scale: (f64, f64), turn: f64) -> EntityType {
    let mut insert = document::entities::Insert::new(block, Vector3::new(x, y, 0.0));
    insert.set_x_scale(scale.0);
    insert.set_y_scale(scale.1);
    insert.rotation = turn;
    EntityType::Insert(Box::new(insert))
}

fn hover_in(app: &OpenCADStudio, cursor: DVec3) -> MeasureGeomCommand {
    let mut command = MeasureGeomCommand::new();
    let _ = command.on_text_input("Q");
    with_unit_context(decimal(), || {
        command
            .object_point_pick()
            .unwrap()
            .object_pick_hover_previews(&app.tabs[app.active_tab].scene, cursor)
    });
    command
}

/// Checks the area and perimeter a Quick click at `at` reports.
fn assert_area(name: &str, app: &OpenCADStudio, at: (f64, f64), area: &str, perimeter: &str) {
    let cursor = DVec3::new(at.0, at.1, 0.0);
    let mut command = hover_in(app, cursor);
    let CmdResult::ReportMeasurement(text) =
        with_unit_context(decimal(), || command.on_point(cursor))
    else {
        panic!("{name}: expected the area");
    };
    let text = text.replace(['\u{2068}', '\u{2069}'], "");
    assert!(
        text.contains(&format!("Area = {area}"))
            && text.contains(&format!("Perimeter = {perimeter}")),
        "{name}: {text}"
    );
}

/// What a Quick click at (`x`, `y`) reports, with or without Shift: the
/// area and perimeter, and how many areas are shown then.
fn click(command: &mut MeasureGeomCommand, x: f64, y: f64, shift: bool) -> (String, usize) {
    command.modifier_keys_mut().unwrap().set_shift(shift);
    let result = with_unit_context(decimal(), || command.on_point(DVec3::new(x, y, 0.0)));
    let text = match result {
        CmdResult::ReportMeasurement(text) => text.replace(['\u{2068}', '\u{2069}'], ""),
        CmdResult::ReportMessage(_) => "values".into(),
        CmdResult::NeedPoint => String::new(),
        _ => panic!("an unexpected result"),
    };
    let shown = command.host_display().unwrap().area_preview_regions();
    (text, shown.unwrap().len())
}

fn total(area: &str, perimeter: &str) -> String {
    format!("Area = {area}, Perimeter = {perimeter}")
}

/// 10 x 4 and 2 x 3, and a 20 x 20 with a 5 x 5 island.
fn rooms() -> OpenCADStudio {
    let entities = vec![
        rectangle(0.0, 0.0, 10.0, 4.0),
        rectangle(20.0, 0.0, 2.0, 3.0),
        rectangle(100.0, 0.0, 20.0, 20.0),
        rectangle(105.0, 5.0, 5.0, 5.0),
    ];
    drawing(vec![], entities)
}

#[test]
fn shift_click_adds_areas_and_takes_a_shown_one_away() {
    let mut command = hover_in(&rooms(), DVec3::new(3.0, 1.0, 0.0));
    let first = (total("40.0000", "28.0000"), 1);
    assert_eq!(click(&mut command, 3.0, 1.0, false), first);
    let both = (total("46.0000", "38.0000"), 2);
    assert_eq!(click(&mut command, 21.0, 1.0, true), both);
    assert_eq!(click(&mut command, 50.0, 1.0, true), both, "open space");
    assert_eq!(click(&mut command, 21.5, 2.0, true), first);
    assert_eq!(click(&mut command, 9.0, 3.0, true), (String::new(), 0));
    // With nothing shown, Shift is a plain click.
    assert_eq!(click(&mut command, 9.0, 3.0, true), first);
    let mut command = hover_in(&rooms(), DVec3::new(3.0, 1.0, 0.0));
    assert_eq!(click(&mut command, 50.0, 1.0, true), ("values".into(), 0));
}

#[test]
fn a_click_without_shift_starts_again() {
    let mut command = hover_in(&rooms(), DVec3::new(3.0, 1.0, 0.0));
    click(&mut command, 3.0, 1.0, false);
    click(&mut command, 21.0, 1.0, true);
    let second = (total("6.0000", "10.0000"), 1);
    assert_eq!(click(&mut command, 21.0, 1.0, false), second);
    assert_eq!(click(&mut command, 21.0, 1.0, false), second);
    assert_eq!(click(&mut command, 50.0, 1.0, false).1, 0, "open space");
}

#[test]
fn an_island_is_an_area_of_its_own() {
    let mut command = hover_in(&rooms(), DVec3::new(101.0, 1.0, 0.0));
    let room = (total("375.0000", "100.0000"), 1);
    assert_eq!(click(&mut command, 101.0, 1.0, false), room);
    let all = (total("400.0000", "120.0000"), 2);
    assert_eq!(click(&mut command, 107.0, 7.0, true), all);
    assert_eq!(click(&mut command, 107.0, 7.0, true), room);
}

#[test]
fn nothing_is_measured_beside_the_areas_shown() {
    let app = rooms();
    let cursor = DVec3::new(3.0, 1.0, 0.0);
    let mut command = hover_in(&app, cursor);
    click(&mut command, 3.0, 1.0, false);
    let move_to = |command: &MeasureGeomCommand, at: DVec3| {
        command
            .object_point_pick()
            .unwrap()
            .object_pick_hover_previews(&app.tabs[app.active_tab].scene, at)
            .len()
    };
    let aside = DVec3::new(30.0, 1.0, 0.0);
    assert_eq!((move_to(&command, aside), labels(&command)), (0, vec![]));
    // The values of the place the cursor left are not printed either.
    assert_eq!(click(&mut command, 30.0, 1.0, false), (String::new(), 0));
    assert!(move_to(&command, cursor) > 0);
    click(&mut command, 3.0, 1.0, false);
    assert!(command.live_readout().unwrap().drop_shown_areas());
    assert!(!command.live_readout().unwrap().drop_shown_areas());
    assert!(move_to(&command, cursor) > 0);
    click(&mut command, 3.0, 1.0, false);
    let _ = command.on_text_input("D");
    let shown = command.host_display().unwrap().area_preview_regions();
    assert_eq!(shown.unwrap().len(), 0, "another option");

    let mut command = hover_in(&app, cursor);
    click(&mut command, 3.0, 1.0, false);
    let raised = crate::command::WorkingPlane {
        origin: DVec3::Z,
        ..Default::default()
    };
    command.set_working_plane(raised);
    let shown = command.host_display().unwrap().area_preview_regions();
    assert_eq!(shown.unwrap().len(), 0, "another plane");
}

#[test]
fn a_quick_click_measures_the_area_inside_the_true_curves() {
    let area = |name: &str, entities, at, area: &str, perimeter: &str| {
        assert_area(name, &drawing(vec![], entities), at, area, perimeter);
    };
    let whole = ("1963.4954", "157.0796");
    area(
        "circle",
        vec![circle(0.0, 0.0, 25.0)],
        (3.0, 4.0),
        whole.0,
        whole.1,
    );
    let (x, y) = (500_000.0, 4_500_000.0);
    area(
        "far circle",
        vec![circle(x, y, 25.0)],
        (x + 3.0, y + 4.0),
        whole.0,
        whole.1,
    );

    let ellipse = Ellipse::from_center_axes(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0), 0.5);
    area(
        "ellipse",
        vec![EntityType::Ellipse(Box::new(ellipse))],
        (1.0, 1.0),
        "157.0796",
        "48.4422",
    );

    // A half disc, as one polyline and as an arc closed by a line.
    let half = ("628.3185", "102.8319");
    let polyline_half = polyline(&[(0.0, 0.0, 0.0), (40.0, 0.0, 1.0)]);
    area(
        "polyline arc",
        vec![polyline_half],
        (15.0, 10.0),
        half.0,
        half.1,
    );
    let arc = Arc::from_coords(20.0, 0.0, 0.0, 20.0, 0.0, HALF_TURN);
    let closed = vec![EntityType::Arc(arc), line((0.0, 0.0), (40.0, 0.0))];
    area("arc and line", closed, (15.0, 10.0), half.0, half.1);

    let hill = vec![parabola(), line((0.0, 0.0), (10.0, 0.0))];
    area("spline and line", hill, (5.0, 1.0), "33.3333", "24.7894");
}

#[test]
fn a_quick_click_measures_between_crossing_curves() {
    let circles = drawing(
        vec![],
        vec![circle(0.0, 0.0, 25.0), circle(25.0, 0.0, 25.0)],
    );
    // The part both circles cover, and the part only the left one covers,
    // whose edge runs along the right circle clockwise.
    assert_area("lens", &circles, (12.5, 0.0), "767.7311", "104.7198");
    assert_area("crescent", &circles, (-10.0, 0.0), "1195.7643", "157.0796");
}

#[test]
fn a_quick_click_takes_the_true_holes_out() {
    let ring = drawing(vec![], vec![circle(0.0, 0.0, 25.0), circle(5.0, 0.0, 10.0)]);
    // 625 pi - 100 pi, and both circumferences.
    assert_area("ring", &ring, (-15.0, 0.0), "1649.3361", "219.9115");
}

#[test]
fn quick_measures_to_the_true_curves_in_a_block() {
    let half_disc = || polyline(&[(0.0, 0.0, 0.0), (40.0, 0.0, 1.0)]);
    let blocks = || {
        vec![
            ("ROUND", vec![circle(0.0, 0.0, 25.0)]),
            ("SMALL", vec![circle(0.0, 0.0, 10.0)]),
            ("HALF", vec![half_disc()]),
            ("HILL", vec![parabola()]),
            ("OUTER", vec![insert("ROUND", 7.0, 0.0, (1.0, 1.0), 0.0)]),
        ]
    };
    let check = |name: &str, placed, cursor: (f64, f64), expected: [&str; 2]| {
        let app = drawing(blocks(), vec![placed]);
        let texts = texts(&hover_in(&app, DVec3::new(cursor.0, cursor.1, 0.0)));
        assert!(
            texts.starts_with(&expected.map(String::from)),
            "{name}: {texts:?}"
        );
    };
    let chords = ["45.8258", "48.9898"];
    let one = (1.0, 1.0);
    check(
        "circle",
        insert("ROUND", 100.0, 50.0, one, 0.0),
        (95.0, 60.0),
        chords,
    );
    check(
        "nested",
        insert("OUTER", 100.0, 50.0, one, 0.0),
        (102.0, 60.0),
        chords,
    );
    let (x, y) = (500_000.0, 4_500_000.0);
    check(
        "far",
        insert("ROUND", x, y, one, 0.0),
        (x - 5.0, y + 10.0),
        chords,
    );
    check(
        "scaled",
        insert("SMALL", 0.0, 0.0, (2.5, 2.5), 0.0),
        (-5.0, 10.0),
        chords,
    );
    // Scaled in X only, a circle is an ellipse of 20 by 10.
    let stretched = insert("SMALL", 0.0, 0.0, (2.0, 1.0), 0.0);
    check("stretched", stretched, (12.0, 3.0), ["38.1576", "16.0000"]);

    let disc = ["34.6410", "19.3649"];
    check(
        "polyline arc",
        insert("HALF", 0.0, 0.0, one, 0.0),
        (15.0, 10.0),
        disc,
    );
    check(
        "mirrored",
        insert("HALF", 0.0, 0.0, (-1.0, 1.0), 0.0),
        (-15.0, 10.0),
        disc,
    );
    check(
        "turned",
        insert("HALF", 0.0, 0.0, one, HALF_TURN),
        (-15.0, -10.0),
        disc,
    );

    let hill = ["6.0000", "1.0000"];
    check(
        "spline",
        insert("HILL", 0.0, 0.0, one, 0.0),
        (3.0, 3.2),
        hill,
    );
}

#[test]
fn a_quick_click_measures_the_area_inside_the_true_curves_of_a_block() {
    let blocks = || {
        vec![
            ("ROUND", vec![circle(0.0, 0.0, 25.0)]),
            ("SMALL", vec![circle(0.0, 0.0, 10.0)]),
            // A chord of the circle, between two points of its drawing.
            (
                "CUT",
                vec![circle(0.0, 0.0, 25.0), line((-25.0, 0.0), (25.0, 0.0))],
            ),
            ("HILL", vec![parabola(), line((0.0, 0.0), (10.0, 0.0))]),
        ]
    };
    let area = |name: &str, placed, at, area: &str, perimeter: &str| {
        assert_area(name, &drawing(blocks(), vec![placed]), at, area, perimeter);
    };
    let one = (1.0, 1.0);
    let round = insert("ROUND", 100.0, 50.0, one, 0.3);
    area("circle", round, (97.0, 54.0), "1963.4954", "157.0796");
    let stretched = insert("SMALL", 0.0, 0.0, (2.0, 1.0), 0.0);
    area("stretched", stretched, (1.0, 1.0), "628.3185", "96.8845");
    area(
        "cut",
        insert("CUT", 0.0, 0.0, one, 0.0),
        (0.0, 5.0),
        "981.7477",
        "128.5398",
    );
    area(
        "spline",
        insert("HILL", 0.0, 0.0, one, 0.0),
        (5.0, 1.0),
        "33.3333",
        "24.7894",
    );
}

#[test]
fn a_quick_click_tells_a_straight_edge_from_the_arc_between_the_same_points() {
    // The arc comes first, and the line joins its two ends.
    let half = || polyline(&[(0.0, 0.0, 1.0), (40.0, 0.0, 0.0)]);
    let at = (20.0, -10.0);
    let app = drawing(vec![], vec![half()]);
    assert_area("polyline", &app, at, "628.3185", "102.8319");
    let placed = insert("HALF", 0.0, 0.0, (1.0, 1.0), 0.0);
    let app = drawing(vec![("HALF", vec![half()])], vec![placed]);
    assert_area("block", &app, at, "628.3185", "102.8319");
}

#[test]
fn a_quick_click_measures_beside_a_line_through_an_ellipse() {
    // Cut so that one side runs over the point where the ellipse closes.
    let ellipse = Ellipse::from_center_axes(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0), 0.5);
    let around = |x| line((x, -20.0), (x, 20.0));
    let app = drawing(vec![], vec![EntityType::Ellipse(Box::new(ellipse)), around(5.0)]);
    assert_area("small side", &app, (7.0, 0.0), "30.7092", "22.7595");
    assert_area("large side", &app, (0.0, 0.0), "126.3704", "43.0032");
}

#[test]
fn quick_measures_in_every_cell_of_a_block_array() {
    let EntityType::Insert(mut cells) = insert("ROUND", 0.0, 0.0, (1.0, 1.0), 0.0) else {
        unreachable!()
    };
    cells.column_count = 3;
    cells.column_spacing = 100.0;
    let blocks = vec![("ROUND", vec![circle(0.0, 0.0, 25.0)])];
    let app = drawing(blocks, vec![EntityType::Insert(cells)]);
    let texts = texts(&hover_in(&app, DVec3::new(195.0, 10.0, 0.0)));
    assert_eq!(texts, ["45.8258", "48.9898"]);
    assert_area("last cell", &app, (195.0, 10.0), "1963.4954", "157.0796");
}

#[test]
fn a_quick_click_measures_beside_an_elliptical_arc_from_any_start() {
    // Half an ellipse, whatever the angle it starts at.
    for degrees in (0..180).step_by(10) {
        let start = f64::from(degrees).to_radians();
        let mut arc =
            Ellipse::from_center_axes(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0), 0.5);
        arc.start_parameter = start;
        arc.end_parameter = start + HALF_TURN;
        let (x, y) = (10.0 * start.cos(), 5.0 * start.sin());
        let app = drawing(
            vec![],
            vec![EntityType::Ellipse(Box::new(arc)), line((x, y), (-x, -y))],
        );
        let inside = (-5.0 * start.sin(), 2.5 * start.cos());
        let perimeter = format!("{:.4}", 24.221_120_55 + 2.0 * x.hypot(y));
        assert_area(
            &format!("{degrees} degrees"),
            &app,
            inside,
            "78.5398",
            &perimeter,
        );
    }
}

#[test]
fn a_quick_click_measures_the_loop_of_a_spline_that_crosses_itself() {
    let points = [(0.0, 0.0), (30.0, 20.0), (-20.0, 20.0), (10.0, 0.0)];
    let points = points.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec();
    let spline = Spline::from_control_points(3, points);
    let app = drawing(vec![], vec![EntityType::Spline(Box::new(spline))]);
    assert_area("loop", &app, (5.0, 10.0), "77.94", "32.45");
}

#[test]
fn a_quick_click_near_a_line_that_stops_short_of_the_circle_stays_beside_it() {
    // The line ends between the circle and the segment that draws it.
    let entities = vec![
        circle(0.0, 0.0, 25.0),
        line((-30.0, 1.6316), (24.92, 1.6316)),
    ];
    let app = drawing(vec![], entities);
    // To one decimal: the gap at the end of the line has no true corner.
    assert_area("cap", &app, (0.0, 10.0), "900.2", "125.");
}

#[test]
fn quick_measures_straight_edges_between_points_of_a_circle_as_straight() {
    // A square of an object that has no curves to tell, in a circle.
    let corners = [(25.0, 0.0), (0.0, 25.0), (-25.0, 0.0), (0.0, -25.0)];
    let mut square = document::entities::Polyline3D::from_points(
        corners.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec(),
    );
    square.close();
    let members = vec![circle(0.0, 0.0, 25.0), EntityType::Polyline3D(Box::new(square))];
    let placed = insert("SQUARE", 0.0, 0.0, (1.0, 1.0), 0.0);
    let app = drawing(vec![("SQUARE", members)], vec![placed]);
    assert_area("block", &app, (1.0, 2.0), "1250.0000", "141.4214");
    let texts = texts(&hover_in(&app, DVec3::new(1.0, 2.0, 0.0)));
    // On the slanted sides, 24 left and right of (1, 2) in all 46.
    assert_eq!(texts[..2], ["46.0000", "48.0000"]);
}

#[test]
fn a_quick_click_measures_a_strongly_stretched_circle_of_a_block() {
    let blocks = vec![("SMALL", vec![circle(0.0, 0.0, 10.0)])];
    let app = drawing(blocks, vec![insert("SMALL", 0.0, 0.0, (10.0, 1.0), 0.0)]);
    assert_area("ellipse", &app, (1.0, 1.0), "3141.5927", "406.3974");
}

#[test]
fn quick_reaches_the_top_of_an_arc_of_a_block_above_its_drawn_segments() {
    let (from, to) = (88.0_f64.to_radians(), 178.0_f64.to_radians());
    let arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, from, to);
    let placed = insert("TOP", 0.0, 0.0, (1.0, 1.0), 0.0);
    let app = drawing(vec![("TOP", vec![EntityType::Arc(arc)])], vec![placed]);
    let command = hover_in(&app, DVec3::new(-100.0, 24.9999, 0.0));
    assert_eq!(texts(&command)[0], "99.9293");
}

#[test]
fn quick_does_not_measure_to_what_is_clipped_off_a_block() {
    let placed = insert("ROUND", 0.0, 0.0, (1.0, 1.0), 0.0);
    let mut app = drawing(vec![("ROUND", vec![circle(0.0, 0.0, 25.0)])], vec![]);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let handle = scene.add_entity(placed);
    // Only the left half shows.
    let half = [[-30.0, -30.0], [0.0, 30.0]];
    assert!(crate::scene::pick::xclip::set_insert_clip(
        &mut scene.session.document,
        handle,
        &half,
        false,
        ([-25.0; 2], [25.0; 2]),
    ));
    let command = hover_in(&app, DVec3::new(5.0, 10.0, 0.0));
    // Only to the frame at x = 0: the right half of the circle is gone.
    assert_eq!(texts(&command), ["5.0000"]);
}

#[test]
fn quick_follows_a_change_of_the_working_plane() {
    let placed = insert("HILL", 0.0, 0.0, (1.0, 1.0), 0.0);
    let app = drawing(vec![("HILL", vec![parabola()])], vec![placed]);
    let scene = &app.tabs[app.active_tab].scene;
    let cursor = DVec3::new(3.0, 3.2, 0.0);
    let mut command = hover_in(&app, cursor);
    assert_eq!(texts(&command), ["6.0000", "1.0000"]);
    // A quarter turn: what was level is upright.
    command.set_working_plane(crate::command::WorkingPlane {
        x: DVec3::Y,
        y: DVec3::NEG_X,
        ..Default::default()
    });
    with_unit_context(decimal(), || {
        let pick = command.object_point_pick().unwrap();
        pick.object_pick_hover_previews(scene, cursor)
    });
    assert_eq!(texts(&command), ["1.0000", "6.0000"]);
}

#[test]
fn quick_does_not_measure_to_what_a_block_hides() {
    let mut hidden = Circle::from_coords(0.0, 0.0, 0.0, 10.0);
    hidden.common.invisible = true;
    let members = vec![EntityType::Circle(hidden), circle(0.0, 0.0, 25.0)];
    let placed = insert("BOTH", 0.0, 0.0, (1.0, 1.0), 0.0);
    let app = drawing(vec![("BOTH", members)], vec![placed]);
    let texts = texts(&hover_in(&app, DVec3::new(-5.0, 0.0, 0.0)));
    assert_eq!(texts, ["50.0000", "48.9898"]);
    assert_area("block", &app, (-5.0, 0.0), "1963.4954", "157.0796");
}
