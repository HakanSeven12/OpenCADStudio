//! HATCH and GRADIENT follow the UCS: their plane, their drawn rectangles and
//! their angles.

use super::super::*;
use document::entities::{BoundaryEdge, Hatch};
use glam::DVec3;

fn hatch_in(ucs: &str, lines: &[&str]) -> (OpenCADStudio, Hatch) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    // Seen from a corner, so that a point can be picked in every plane.
    for line in ["VIEW SWISO", ucs].iter().chain(lines) {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    let tab = &app.tabs[app.active_tab];
    let hatch = tab.scene.session.document.model_space_entities().find_map(|e| match e {
        document::EntityType::Hatch(h) => Some((**h).clone()),
        _ => None,
    });
    let hatch = hatch.unwrap_or_else(|| panic!("no hatch in {ucs} from {lines:?}"));
    (app, hatch)
}

/// The box of the hatch's boundary, in the UCS.
fn extents(app: &OpenCADStudio, hatch: &Hatch) -> [DVec3; 2] {
    let plane = crate::entities::curve::ocs_plane(hatch.normal, hatch.elevation);
    let [origin, x, y] = [plane.origin, plane.x_axis, plane.y_axis].map(DVec3::from_array);
    let ucs = app.tabs[app.active_tab].ucs_xform();
    let mut points = Vec::new();
    for edge in hatch.paths.iter().flat_map(|path| &path.edges) {
        match edge {
            BoundaryEdge::Polyline(line) => points.extend(line.vertices.iter().map(|v| [v.x, v.y])),
            BoundaryEdge::Line(line) => points.push([line.start.x, line.start.y]),
            _ => panic!("straight boundaries only"),
        }
    }
    let world = points.iter().map(|p| ucs.to_ucs(origin + x * p[0] + y * p[1]));
    let min = world.clone().reduce(DVec3::min).unwrap();
    [min, world.reduce(DVec3::max).unwrap()]
}

const PLANES: [&str; 4] = ["UCS Z 30", "UCS X 90", "UCS 1,2,5 \"\"", "UCS Y 40"];

fn assert_fills_the_rectangle(ucs: &str, lines: &[&str]) {
    let (app, hatch) = hatch_in(ucs, lines);
    let [min, max] = extents(&app, &hatch);
    let off = min.distance(DVec3::ZERO) + max.distance(DVec3::new(10.0, 8.0, 0.0));
    assert!(off < 1e-5, "{ucs} {lines:?}: {min} to {max}");
}

#[test]
fn a_rectangle_drawn_for_a_hatch_lies_in_the_ucs() {
    for ucs in PLANES {
        assert_fills_the_rectangle(ucs, &["HATCH D R 0,0 10,8"]);
        assert_fills_the_rectangle(ucs, &["GRADIENT D R 0,0 10,8"]);
    }
}

#[test]
fn a_gradient_fills_an_area_of_the_ucs() {
    for ucs in PLANES {
        assert_fills_the_rectangle(ucs, &["PLINE 0,0 10,0 10,8 0,8 C", "GRADIENT K 5,4 \"\""]);
    }
}

#[test]
fn the_angle_of_a_hatch_is_measured_from_the_x_axis_of_the_ucs() {
    for (ucs, typed, wanted) in [("UCS Z 30", 0, 30.0), ("UCS Z 30", 45, 75.0), ("UCS W", 45, 45.0)] {
        let pattern = format!("-HATCH P ANSI31 1 {typed} 5,4 \"\"");
        let (_, hatch) = hatch_in(ucs, &["PLINE 0,0 10,0 10,8 0,8 C", &pattern]);
        let angles = [hatch.pattern_angle, hatch.pattern.lines[0].angle - 45_f64.to_radians()];
        for angle in angles.map(f64::to_degrees) {
            assert!((angle - wanted).abs() < 1e-4, "{ucs}, {typed} typed: {angle}");
        }
    }
}
