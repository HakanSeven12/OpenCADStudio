//! ARRAYPOLAR keeps the height of its objects, whatever height its centre
//! point has.

use crate::app::OpenCADStudio;
use document::EntityType;

/// The heights of the circles that exploding the array leaves.
fn heights(center: &str) -> Vec<f64> {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in ["CIRCLE 10,0,5 2", &format!("ARRAYPOLAR ALL \"\" {center} 4 360"), "EXPLODE ALL \"\""] {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    let document = &app.tabs[app.active_tab].scene.session.document;
    document
        .model_space_entities()
        .filter_map(|entity| match entity {
            EntityType::Circle(circle) => Some(circle.center.z),
            _ => None,
        })
        .collect()
}

#[test]
fn a_polar_array_keeps_the_height_of_its_objects() {
    for center in ["0,0", "0,0,5", "0,0,20"] {
        let heights = heights(center);
        assert_eq!(heights.len(), 4, "centre {center}: {heights:?}");
        assert!(heights.iter().all(|z| (z - 5.0).abs() < 1e-9), "centre {center}: {heights:?}");
    }
}
