//! EXTRUDE and REVOLVE of a region whose outline has holes in it.
use super::OpenCADStudio;
use document::EntityType;
use std::f64::consts::{PI, TAU};

/// Runs the lines and returns the volume of the only solid they leave.
fn volume_after(lines: &[&str]) -> f64 {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        app.tabs[app.active_tab].scene.session.deselect_all();
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
        assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{line} did not finish");
    }
    let scene = &app.tabs[app.active_tab].scene;
    let solids: Vec<_> = scene
        .session
        .document
        .entities()
        .filter(|entity| matches!(entity, EntityType::Solid3D(_)))
        .map(|entity| entity.common().handle)
        .collect();
    let [solid] = solids[..] else {
        panic!("{lines:?} left {} solids", solids.len());
    };
    crate::scene::model::solid_model::volume(&scene.models.solid_models[&solid])
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1.0e-6 * expected, "{actual} instead of {expected}");
}

const ROUND_HOLE: [&str; 3] = [
    "RECTANG 10,0 30,20",
    "CIRCLE 20,10 5",
    "REGION ALL \"\"",
];
const SQUARE_HOLE: [&str; 3] = [
    "RECTANG 10,0 30,20",
    "RECTANG 15,5 25,15",
    "REGION ALL \"\"",
];

#[test]
fn a_region_with_a_hole_extrudes_and_revolves() {
    for (shape, area) in [(ROUND_HOLE, 400.0 - 25.0 * PI), (SQUARE_HOLE, 300.0)] {
        let with = |edit| {
            let mut lines = shape.to_vec();
            lines.extend(["SUBTRACT 10,1 \"\" 15,10 \"\"", edit]);
            volume_after(&lines)
        };
        close(with("EXTRUDE ALL \"\" 7"), area * 7.0);
        // Both outlines have their centre 20 from the axis.
        close(with("REVOLVE ALL \"\" 0,0 0,1 360"), area * 20.0 * TAU);
    }
}
