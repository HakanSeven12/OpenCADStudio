//! HATCH, GRADIENT and BOUNDARY work at the height of the objects around the
//! picked point, not only in the plane of the UCS.

use super::super::*;
use document::EntityType;

fn drawn(lines: &[&str]) -> Vec<EntityType> {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    let document = &app.tabs[app.active_tab].scene.session.document;
    document.model_space_entities().cloned().collect()
}

fn hatch_heights(lines: &[&str]) -> Vec<f64> {
    drawn(lines)
        .iter()
        .filter_map(|entity| match entity {
            EntityType::Hatch(hatch) => Some(hatch.elevation),
            _ => None,
        })
        .collect()
}

const OUTLINES: [&[&str]; 3] = [
    &["CIRCLE 5,5,3 4"],
    &["ELEVATION 3", "PLINE 0,0 10,0 10,10 0,10 C", "ELEVATION 0"],
    &["LINE 0,0,3 10,0,3 10,10,3 0,10,3 C"],
];

fn after<'a>(first: &[&'a str], then: &[&'a str]) -> Vec<&'a str> {
    [first, then].concat()
}

#[test]
fn a_hatch_takes_the_height_of_its_outline() {
    for outline in OUTLINES {
        for hatch in ["-HATCH 5,5 \"\"", "-HATCH S ALL \"\" \"\"", "GRADIENT K 5,5 \"\""] {
            let heights = hatch_heights(&after(outline, &[hatch]));
            assert_eq!(heights, [3.0], "{outline:?} {hatch}");
        }
    }
}

#[test]
fn an_outline_in_the_plane_of_the_ucs_goes_before_a_raised_one() {
    let both = ["CIRCLE 5,5,3 4", "CIRCLE 5,5 2"];
    assert_eq!(hatch_heights(&after(&both, &["-HATCH 5,5 \"\""])), [0.0]);
    // The point lies in the raised circle only.
    assert_eq!(hatch_heights(&after(&both, &["-HATCH 8,5 \"\""])), [3.0]);
}

#[test]
fn the_highest_closed_outline_around_the_point_is_filled() {
    let lines = ["CIRCLE 5,5,3 4", "CIRCLE 5,5,6 2", "LINE 0,0,9 10,10,9 \"\"", "-HATCH 5,5 \"\""];
    assert_eq!(hatch_heights(&lines), [6.0]);
}

#[test]
fn objects_selected_at_two_heights_are_not_hatched() {
    let lines = ["CIRCLE 5,5,3 4", "CIRCLE 5,5,6 2", "-HATCH S ALL \"\" \"\""];
    assert_eq!(hatch_heights(&lines), [0.0; 0]);
}

#[test]
fn a_boundary_takes_the_height_of_its_outline() {
    for outline in OUTLINES {
        let entities = drawn(&after(outline, &["BOUNDARY 5,5 \"\""]));
        let Some(EntityType::LwPolyline(boundary)) = entities.last() else {
            panic!("{outline:?}: no boundary");
        };
        assert_eq!(boundary.elevation, 3.0, "{outline:?}");
    }
}

#[test]
fn a_boundary_drawn_for_a_hatch_keeps_its_height() {
    for shape in ["HATCH D C 5,5,3 4", "HATCH D 0,0,3 10,0,3 10,10,3 C"] {
        assert_eq!(hatch_heights(&[shape]), [3.0], "{shape}");
    }
}
