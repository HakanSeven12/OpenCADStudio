//! An associative hatch in a drawing in national grid coordinates keeps to the
//! area it was picked in when an object along its edge changes.
use super::OpenCADStudio;
use document::entities::BoundaryEdge;
use document::EntityType;

/// The car park of the test, in its own axes, turned and placed in the grid.
fn at(turn: f64, x: f64, y: f64) -> String {
    let (sin, cos) = turn.to_radians().sin_cos();
    format!("{:.12},{:.12}", 200_000.0 + x * cos - y * sin, 450_000.0 + x * sin + y * cos)
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let task = app.run_command_line(line);
    app.drive_headless_task(task).unwrap();
}

fn hatched_area(app: &OpenCADStudio) -> f64 {
    let hatch = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Hatch(hatch) => Some(hatch),
            _ => None,
        })
        .expect("the hatch");
    let [BoundaryEdge::Polyline(ring)] = hatch.paths[0].edges.as_slice() else {
        panic!("a picked boundary of lines is one polyline");
    };
    let ring: Vec<_> = ring.vertices.iter().map(|vertex| [vertex.x, vertex.y]).collect();
    ocs_geom::geom2d::signed_area(&ring).abs()
}

#[test]
fn a_dimension_on_the_edge_of_a_hatched_area_leaves_the_hatch_in_its_area() {
    for turn in [0.0, 23.5, 200.0] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let p = |x, y| at(turn, x, y);
        run(&mut app, &format!("PLINE {} {} {} {} C", p(0.0, 0.0), p(25.0, 0.0), p(25.0, 11.0), p(0.0, 11.0)));
        for bay in 1..10 {
            let x = 2.5 * f64::from(bay);
            run(&mut app, &format!("LINE {} {} ", p(x, 6.0), p(x, 11.0)));
        }
        run(&mut app, &format!("LINE {} {} ", p(0.0, 6.0), p(25.0, 6.0)));
        run(&mut app, "ZOOM E");
        run(&mut app, &format!("-HATCH {} ", p(12.0, 3.0)));
        assert!((hatched_area(&app) - 150.0).abs() < 1e-3, "{turn}: {}", hatched_area(&app));
        run(&mut app, &format!("DIMALIGNED {} {} {}", p(0.0, 0.0), p(25.0, 0.0), p(12.0, -3.0)));
        assert!((hatched_area(&app) - 150.0).abs() < 1e-3, "{turn}: {}", hatched_area(&app));
    }
}
