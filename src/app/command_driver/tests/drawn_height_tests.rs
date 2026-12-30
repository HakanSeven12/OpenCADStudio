//! RECTANG, REVCLOUD and WIPEOUT draw at the height of their first point:
//! ELEVATION's, or the one typed with it.

use super::super::*;
use document::EntityType;
use glam::DVec3;

/// The height above the UCS of the one object that `lines` draw.
fn height(lines: &[&str]) -> f64 {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    let tab = &app.tabs[app.active_tab];
    let drawn: Vec<_> = tab.scene.session.document.model_space_entities().collect();
    assert_eq!(drawn.len(), 1, "{lines:?}");
    let world = match drawn[0] {
        EntityType::LwPolyline(line) => {
            DVec3::new(line.normal.x, line.normal.y, line.normal.z) * line.elevation
        }
        EntityType::Wipeout(wipeout) => {
            let at = wipeout.insertion_point;
            DVec3::new(at.x, at.y, at.z)
        }
        other => panic!("{lines:?} drew {other:?}"),
    };
    tab.ucs_xform().to_ucs(world).z
}

const SHAPES: [&[&str]; 4] = [
    &["RECTANG 0,0 10,8"],
    &["REVCLOUD R 0,0 10,8"],
    &["REVCLOUD P 0,0 10,0 10,8 \"\""],
    &["WIPEOUT 0,0 10,0 10,8 \"\""],
];

#[test]
fn shapes_are_drawn_at_the_current_elevation() {
    for ucs in ["UCS W", "UCS X 90", "UCS 1,2,3 \"\""] {
        for elevation in [0.0, 5.0] {
            let set = format!("ELEVATION {elevation}");
            for shape in SHAPES {
                let mut lines = vec!["VIEW SWISO", ucs, &set];
                lines.extend(shape);
                let height = height(&lines);
                assert!((height - elevation).abs() < 1e-6, "{lines:?}: {height}");
            }
        }
    }
}

#[test]
fn a_height_typed_with_the_first_corner_is_kept() {
    for shape in [
        "RECTANG 0,0,4 10,8",
        "REVCLOUD R 0,0,4 10,8",
        "WIPEOUT 0,0,4 10,0 10,8 \"\"",
    ] {
        let height = height(&[shape]);
        assert!((height - 4.0).abs() < 1e-9, "{shape}: {height}");
    }
}

#[test]
fn the_elevation_option_of_rectang_goes_before_the_current_elevation() {
    let drawn = height(&["ELEVATION 5", "RECTANG E 3 0,0 10,8"]);
    assert!((drawn - 3.0).abs() < 1e-9, "{drawn}");
}
