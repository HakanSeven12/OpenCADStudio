//! DIMCENTER and CENTERMARK draw along the axes of the UCS.

use super::super::*;
use document::entities::CenterMarkAssociation;
use glam::DVec3;

fn after(lines: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in ["VIEW SWISO"].iter().chain(lines) {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    app
}

fn lines(app: &OpenCADStudio) -> Vec<document::Line> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document.model_space_entities().filter_map(|e| match e {
        document::EntityType::Line(line) => Some(line.clone()),
        _ => None,
    }).collect()
}

/// Whether `v` runs along the X or the Y axis of the current UCS.
fn along_an_axis(app: &OpenCADStudio, v: DVec3) -> bool {
    let plane = app.tabs[app.active_tab].ucs_xform().working_plane();
    let v = v.normalize();
    v.dot(plane.x).abs() > 1.0 - 1e-9 || v.dot(plane.y).abs() > 1.0 - 1e-9
}

#[test]
fn a_centre_cross_lies_along_the_axes_of_the_ucs() {
    for ucs in ["UCS W", "UCS Z 30", "UCS X 180", "UCS X 30"] {
        let app = after(&[ucs, "CIRCLE 5,5 3", "DIMCENTER 8,5"]);
        let cross = lines(&app);
        assert_eq!(cross.len(), 2, "{ucs}");
        for line in cross {
            let v = line.end - line.start;
            assert!(along_an_axis(&app, DVec3::new(v.x, v.y, v.z)), "{ucs}: {v:?}");
        }
    }
}

#[test]
fn a_centre_mark_lies_along_the_axes_of_the_ucs() {
    for ucs in ["UCS W", "UCS Z 30", "UCS X 180"] {
        let app = after(&[ucs, "CIRCLE 5,5 3", "CENTERMARK 8,5 \"\""]);
        let marks = lines(&app);
        let association = CenterMarkAssociation::read(&marks[0].common.extended_data).unwrap();
        for axis in [association.plane_x, association.plane_y] {
            assert!(along_an_axis(&app, DVec3::new(axis.x, axis.y, axis.z)), "{ucs}: {axis:?}");
        }
    }
}
