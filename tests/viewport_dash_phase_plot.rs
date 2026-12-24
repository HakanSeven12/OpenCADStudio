//! A dashed line that runs out of a paper-space viewport must plot the dashes
//! of the whole line, cut at the edge, not a pattern fitted to the visible part.
#![cfg(not(target_arch = "wasm32"))]

use document::entities::{Circle, LwPolyline, LwVertex, Viewport};
use document::tables::linetype::LineTypeElement;
use document::tables::LineType;
use document::types::{Vector2, Vector3};
use document::EntityType;
use OpenCADStudio::output::plot::dash_runs;
use OpenCADStudio::scene::Scene;

/// The dashes of `entity` in a 20 x 20 mm viewport around (50, 50) that shows
/// x from -50 to 150 and y from -100 to 100 at 1:10, as x and y intervals.
fn dashes(mut entity: EntityType) -> Vec<[f64; 4]> {
    let mut scene = Scene::new();
    scene.session.document = OpenCADStudio::io::load_bytes(
        "embedded-image-print.dxf",
        include_bytes!("fixtures/embedded-image-print.dxf").to_vec(),
    )
    .expect("fixture DXF with a Layout1");
    let mut dashed = LineType::new("D");
    dashed.handle = scene.session.document.allocate_handle();
    dashed.add_element(LineTypeElement::dash(20.0));
    dashed.add_element(LineTypeElement::space(20.0));
    dashed.pattern_length = 40.0;
    scene.session.document.line_types.add(dashed).unwrap();
    scene.set_current_layout("Model".into());
    entity.common_mut().linetype = "D".into();
    scene.add_entity(entity);

    scene.set_current_layout("Layout1".into());
    // The layout brings its own setting.
    scene.session.document.header.paper_space_linetype_scaling = false;
    let mut viewport = Viewport::new();
    viewport.center = Vector3::new(50.0, 50.0, 0.0);
    viewport.width = 20.0;
    viewport.height = 20.0;
    viewport.view_height = 200.0;
    viewport.view_center = Vector3::new(50.0, 0.0, 0.0);
    viewport.id = 2;
    viewport.status.is_on = true;
    scene.add_entity(EntityType::Viewport(Box::new(viewport)));

    let (_paper, model) = scene.plot_wire_groups(None);
    model
        .iter()
        .filter(|wire| wire.pattern_length() > 0.0)
        .flat_map(|wire| dash_runs(wire, 200.0, 1.0, 0.0, None).expect("dashes"))
        .map(|run| {
            let (a, b) = (run[0], run[run.len() - 1]);
            [a.x, a.y, b.x, b.y]
        })
        .collect()
}

fn polyline(points: &[(f64, f64)]) -> LwPolyline {
    let mut polyline = LwPolyline::new();
    polyline.vertices =
        points.iter().map(|&(x, y)| LwVertex::new(Vector2::new(x, y))).collect();
    polyline
}

fn assert_runs(found: &[[f64; 4]], wanted: &[[f64; 4]]) {
    assert_eq!(found.len(), wanted.len(), "{found:?}");
    for (a, b) in found.iter().zip(wanted) {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3), "{found:?}");
    }
}

#[test]
fn a_line_leaving_the_viewport_keeps_its_dashes() {
    // 220 long: dashes at 0-20, 40-60, ... 200-220 from x = -20, and the edge
    // at x = 150 cuts the one from 140 to 160.
    let found = dashes(EntityType::LwPolyline(polyline(&[(-20.0, 0.0), (200.0, 0.0)])));
    assert_runs(
        &found,
        &[
            [43.0, 50.0, 45.0, 50.0],
            [47.0, 50.0, 49.0, 50.0],
            [51.0, 50.0, 53.0, 50.0],
            [55.0, 50.0, 57.0, 50.0],
            [59.0, 50.0, 60.0, 50.0],
        ],
    );
}

#[test]
fn each_segment_of_a_polyline_keeps_its_own_dashes() {
    // Two segments of 100, the second half outside: 60 = 40 + 20 fits, and 100
    // does too, so both start and end on a whole dash of 20.
    let found = dashes(EntityType::LwPolyline(polyline(&[
        (-10.0, 0.0),
        (90.0, 0.0),
        (190.0, 0.0),
    ])));
    assert_runs(
        &found,
        &[
            [44.0, 50.0, 46.0, 50.0],
            [48.0, 50.0, 50.0, 50.0],
            [52.0, 50.0, 54.0, 50.0],
            [54.0, 50.0, 56.0, 50.0],
            [58.0, 50.0, 60.0, 50.0],
        ],
    );
}

#[test]
fn a_circle_cut_by_the_viewport_keeps_the_dashes_of_the_whole_circle() {
    // Radius 120 around the view's middle: only the corners show.
    let radius = 120.0;
    let mut circle = Circle::new();
    circle.center = Vector3::new(50.0, 0.0, 0.0);
    circle.radius = radius;
    let found = dashes(EntityType::Circle(circle));
    let periods = (std::f64::consts::TAU * radius / 40.0).round();
    let phase = |x: f64, y: f64| {
        let turn = (y - 50.0).atan2(x - 50.0).rem_euclid(std::f64::consts::TAU);
        (turn / std::f64::consts::TAU * periods).rem_euclid(1.0)
    };
    assert!(found.len() >= 4, "{found:?}");
    for [x0, y0, x1, y1] in found {
        let middle = phase((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        assert!(middle < 0.51, "a dash in the gap of the whole circle: {middle}");
    }
}
