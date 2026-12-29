//! A paste follows the UCS: what lies along the X axis of the UCS it was
//! copied in lies along the X axis of the UCS it is pasted in (#6235).

use super::super::*;

fn run(app: &mut OpenCADStudio, line: &str) {
    let task = app.run_command_line(line);
    app.drive_headless_task(task).unwrap();
}

/// A drawing with a line from 1,2 to 11,2 of a UCS turned by `source`
/// degrees, copied; then a second drawing with its UCS turned by `target`.
fn copied(source: f64, target: f64) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    run(&mut app, &format!("UCS Z {source}"));
    run(&mut app, "LINE 1,2 11,2 \"\"");
    run(&mut app, "COPYCLIP ALL \"\"");
    app.automation_op(r#"{"op":"new"}"#);
    run(&mut app, "UCS W");
    run(&mut app, &format!("UCS Z {target}"));
    app
}

/// The drawing's lines as start and end in its current UCS.
fn lines(app: &OpenCADStudio) -> Vec<[glam::DVec3; 2]> {
    let tab = &app.tabs[app.active_tab];
    let ucs = tab.ucs_xform();
    let at = |p: document::types::Vector3| ucs.to_ucs(glam::DVec3::new(p.x, p.y, p.z));
    tab.scene.session.document.model_space_entities().filter_map(|e| match e {
        document::EntityType::Line(l) => Some([at(l.start), at(l.end)]),
        _ => None,
    }).collect()
}

fn near(lines: &[[glam::DVec3; 2]], start: [f64; 2], end: [f64; 2]) {
    let [[a, b]] = lines else { panic!("one line, not {lines:?}") };
    let off = a.distance(glam::DVec3::new(start[0], start[1], 0.0)) + b.distance(glam::DVec3::new(end[0], end[1], 0.0));
    assert!(off < 1e-6, "{lines:?}");
}

#[test]
fn a_paste_follows_the_ucs() {
    for (source, target) in [(84.85, 0.0), (0.0, 30.0), (30.0, 100.0), (40.0, 40.0)] {
        let mut app = copied(source, target);
        run(&mut app, "PASTECLIP 50,60");
        near(&lines(&app), [50.0, 60.0], [60.0, 60.0]);
        app.undo_active_tab();
        assert!(lines(&app).is_empty(), "{source} {target}: one undo step");
    }
}

/// The preview at the cursor is turned as the pasted objects are.
#[test]
fn the_paste_preview_follows_the_ucs() {
    let mut app = copied(84.85, 0.0);
    run(&mut app, "PASTECLIP");
    let i = app.active_tab;
    let command = app.tabs[i].active_cmd.as_mut().expect("PASTECLIP asks for a point");
    let wires = command.on_preview_wires(glam::DVec3::new(50.0, 60.0, 0.0));
    let points: Vec<_> = wires.iter().flat_map(|w| w.points.iter()).collect();
    assert!(points.len() >= 2 && points.iter().all(|p| (p[1] - 60.0).abs() < 1e-3), "{points:?}");
}

/// The rectangle in #6235, at survey coordinates. Both the copy base and
/// the pick have fractions that would be lost in a single-precision offset.
#[test]
fn a_turned_rectangle_preview_matches_the_paste_at_survey_coordinates() {
    use glam::DVec3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    run(&mut app, "UCS Z 84.85");
    run(&mut app, "RECTANG 600000.125,5123456.375 600008.125,5123459.375");
    run(&mut app, "COPYCLIP ALL \"\"");
    app.automation_op(r#"{"op":"new"}"#);
    run(&mut app, "UCS W");
    run(&mut app, "PASTECLIP");

    let pick = DVec3::new(612_345.125, 5_123_456.125, 0.0);
    let i = app.active_tab;
    let cmd = app.tabs[i]
        .active_cmd
        .as_mut()
        .expect("paste asks for a point");
    let wires = cmd.on_preview_wires(pick);
    let preview: Vec<_> = wires
        .iter()
        .flat_map(|w| (0..w.points.len()).map(move |j| w.point_world(j, 100.0)))
        .collect();
    let result = cmd.on_point(pick);
    let task = app.apply_cmd_result(result);
    app.drive_headless_task(task).unwrap();

    let doc = &app.tabs[i].scene.session.document;
    let rect = doc
        .model_space_entities()
        .find_map(|e| match e {
            document::EntityType::LwPolyline(rect) => Some(rect),
            _ => None,
        })
        .expect("pasted rectangle");
    assert_eq!(rect.vertices.len(), 4);
    let x = DVec3::X * 8.0;
    let y = DVec3::Y * 3.0;
    for p in [pick, pick + x, pick + x + y, pick + y] {
        assert!(
            rect.vertices.iter().any(|v| {
                DVec3::new(v.location.x, v.location.y, rect.elevation).abs_diff_eq(p, 1e-6)
            }),
            "missing pasted corner {p:?}"
        );
        assert!(
            preview.iter().any(|q| q.abs_diff_eq(p, 1e-6)),
            "missing preview corner {p:?} in {preview:?}"
        );
    }
}

/// Objects that come onto a locked layer are turned too.
#[test]
fn a_paste_onto_a_locked_layer_follows_the_ucs() {
    let mut app = copied(84.85, 0.0);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.layers.get_mut("0").unwrap().flags.locked = true;
    run(&mut app, "PASTECLIP 50,60");
    near(&lines(&app), [50.0, 60.0], [60.0, 60.0]);
}

/// The world coordinates stay with PASTEORIG.
#[test]
fn pasteorig_keeps_the_world_coordinates() {
    let mut app = copied(90.0, 0.0);
    run(&mut app, "PASTEORIG");
    near(&lines(&app), [-2.0, 1.0], [-2.0, 11.0]);
}

/// PASTEBLOCK too, also back into the drawing itself: its block has the axes
/// of the UCS the objects were copied in.
#[test]
fn a_pasted_block_follows_the_ucs() {
    for (source, target) in [(84.85, 0.0), (0.0, 30.0), (40.0, 40.0)] {
        let mut app = copied(source, target);
        run(&mut app, "PASTEBLOCK 50,60");
        run(&mut app, "EXPLODE ALL \"\"");
        near(&lines(&app), [50.0, 60.0], [60.0, 60.0]);
    }
}

/// A UCS that is tilted, not only turned about Z.
#[test]
fn a_paste_follows_a_tilted_ucs() {
    let mut app = copied(0.0, 0.0);
    run(&mut app, "UCS X 90");
    run(&mut app, "PASTECLIP 5,6");
    near(&lines(&app), [5.0, 6.0], [15.0, 6.0]);
}
