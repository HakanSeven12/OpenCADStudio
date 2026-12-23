//! Constraints on an object that an edit command cuts, splits or renumbers:
//! they stay on the piece they were put on and never pull the edit back.
use super::OpenCADStudio;
use crate::scene::parametric_constraints::ConstraintKind;
use document::EntityType;

fn run(app: &mut OpenCADStudio, lines: &[&str]) {
    for line in lines {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "{line} did not finish"
        );
        app.tabs[app.active_tab].scene.session.deselect_all();
    }
}

fn drawing(lines: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    run(&mut app, lines);
    app
}

fn vertices(app: &OpenCADStudio) -> Vec<[f64; 2]> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::LwPolyline(polyline) => Some(
                polyline
                    .vertices
                    .iter()
                    .map(|v| [v.location.x, v.location.y])
                    .collect(),
            ),
            _ => None,
        })
        .expect("a polyline")
}

fn has_vertex(app: &OpenCADStudio, x: f64, y: f64) -> bool {
    vertices(app)
        .iter()
        .any(|v| (v[0] - x).hypot(v[1] - y) < 1.0e-6)
}

fn kinds(app: &OpenCADStudio) -> Vec<ConstraintKind> {
    app.tabs[app.active_tab]
        .scene
        .session
        .parametric_constraints
        .iter()
        .flat_map(|set| set.constraints.iter().map(|c| c.kind))
        .collect()
}

fn count(app: &OpenCADStudio, kind: ConstraintKind) -> usize {
    kinds(app).into_iter().filter(|k| *k == kind).count()
}

fn lines(app: &OpenCADStudio) -> Vec<[f64; 4]> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Line(l) => Some([l.start.x, l.start.y, l.end.x, l.end.y]),
            _ => None,
        })
        .collect()
}

fn close(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0e-6)
}

#[test]
fn a_fillet_keeps_the_shape_of_a_constrained_rectangle() {
    let mut app = drawing(&[
       "RECTANG 0,0 50,30",
       "AUTOCONSTRAIN ALL \"\"",
       "FILLET R 5 25,0 50,15",
    ]);
    assert_eq!(vertices(&app).len(), 5);
    for [x, y] in [[0.0, 0.0], [45.0, 0.0], [50.0, 5.0], [50.0, 30.0], [0.0, 30.0]] {
        assert!(has_vertex(&app, x, y), "{x},{y}: {:?}", vertices(&app));
    }
    assert_eq!(count(&app, ConstraintKind::Horizontal), 2);
    assert_eq!(count(&app, ConstraintKind::Vertical), 2);

    // The constraints sit on the straight sides, so another corner works too
    // and a dimension still finds its points.
    run(&mut app, &["CHAMFER D 5 5 0,15 25,30"]);
    assert_eq!(vertices(&app).len(), 6);
    assert!(has_vertex(&app, 0.0, 25.0) && has_vertex(&app, 5.0, 30.0));
    run(&mut app, &["DCVERTICAL 0,0 0,25 -10,15 25"]);
    assert_eq!(count(&app, ConstraintKind::Vertical), 2);
    assert!(has_vertex(&app, 0.0, 25.0));

    // One undo brings back the corner and what was on it.
    let _ = app.automation_op(r#"{"op":"undo"}"#);
    let _ = app.automation_op(r#"{"op":"undo"}"#);
    let _ = app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!(vertices(&app).len(), 4);
    assert!(has_vertex(&app, 50.0, 0.0));
    assert_eq!(kinds(&app).len(), 4);
}

#[test]
fn a_fillet_lets_the_joined_ends_go() {
    let app = drawing(&[
       "LINE 0,0 50,0 \"\"",
       "LINE 50,0 50,30 \"\"",
       "AUTOCONSTRAIN ALL \"\"",
       "FILLET R 5 25,0 50,15",
    ]);
    let lines = lines(&app);
    assert!(lines.iter().any(|l| close(l, &[0.0, 0.0, 45.0, 0.0])), "{lines:?}");
    assert!(lines.iter().any(|l| close(l, &[50.0, 5.0, 50.0, 30.0])), "{lines:?}");
    assert_eq!(count(&app, ConstraintKind::Coincident), 0);
    assert_eq!(count(&app, ConstraintKind::Horizontal), 1);
}

#[test]
fn a_trim_takes_the_dimension_of_the_lost_end_with_it() {
    let app = drawing(&[
       "LINE 0,0 50,0 \"\"",
       "LINE 30,-10 30,10 \"\"",
       "DCLINEAR 0,0 50,0 25,-20 50",
       "TRIM 45,0 \"\"",
    ]);
    let lines = lines(&app);
    assert!(lines.iter().any(|l| close(l, &[0.0, 0.0, 30.0, 0.0])), "{lines:?}");
    assert_eq!(kinds(&app).len(), 0);
    let scene = &app.tabs[app.active_tab].scene;
    assert!(!scene
        .session
        .document
        .entities()
        .any(|e| matches!(e, EntityType::Dimension(_))));
    assert_eq!(scene.named_parameters().len(), 0);
}

#[test]
fn reversing_a_polyline_keeps_its_constraints_on_their_sides() {
    let mut app = drawing(&["PLINE 0,0 50,0 60,20 0,20 \"\""]);
    run(&mut app, &["GCFIX 0,0", "DCLINEAR 0,0 50,0 25,-20 50"]);
    let before = vertices(&app);
    run(&mut app, &["REVERSE ALL \"\""]);
    let mut after = vertices(&app);
    assert_ne!(before, after, "the vertices run the other way");
    after.reverse();
    assert!(before
        .iter()
        .zip(&after)
        .all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0e-6));
    // The dimension is still the bottom side's.
    run(&mut app, &["-PARAMETERS E d1 40"]);
    assert!(has_vertex(&app, 40.0, 0.0), "{:?}", vertices(&app));
    assert!(has_vertex(&app, 0.0, 20.0));
}

#[test]
fn a_break_or_an_extend_keeps_the_end_it_does_not_touch() {
    for (edit, expected) in [
        ("BREAK 20,0 30,0", &[[0.0, 0.0, 20.0, 0.0], [30.0, 0.0, 50.0, 0.0]][..]),
        ("EXTEND 45,0 \"\"", &[[0.0, 0.0, 80.0, 0.0]]),
    ] {
        let app = drawing(&[
            "LINE 0,0 50,0 \"\"",
            "LINE 80,-10 80,10 \"\"",
            "DCLINEAR 0,0 50,0 25,-20 50",
            edit,
        ]);
        let lines = lines(&app);
        for piece in expected {
            assert!(lines.iter().any(|l| close(l, piece)), "{edit}: {lines:?}");
        }
        assert_eq!(kinds(&app).len(), 0, "{edit}");
    }
}
