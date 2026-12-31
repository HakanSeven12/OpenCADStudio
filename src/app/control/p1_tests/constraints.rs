//! Edits of geometry under parametric constraints.

use super::*;

/// A line end from the `geometry` query, as (x, y).
fn line_point(entity: &Value, key: &str) -> (f64, f64) {
    let p = entity[key].as_array().expect("the line reports both ends");
    (p[0].as_f64().expect("x"), p[1].as_f64().expect("y"))
}

/// Whether a point is within solver tolerance of where it was drawn.
fn stays(p: (f64, f64), want: (f64, f64)) -> bool {
    (p.0 - want.0).abs() < 1e-9 && (p.1 - want.1).abs() < 1e-9
}

/// A fixed entity must not move under a grip drag: the constraint that
/// reports itself applied has to hold the geometry where it was drawn.
#[test]
fn a_fixed_entity_resists_a_grip_drag() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[10,5,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "a fixed line stays where it was drawn: {q}"
    );
}

/// A command transform must leave a fixed entity where it was, and say why.
#[test]
fn a_fixed_entity_resists_a_move() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    let moved = app.automation_op(r#"{"op":"run","cmd":"MOVE 0,0,0 5,5,0"}"#);
    assert_eq!(moved["ok"], json!(false), "{moved}");
    assert!(
        moved["error"]
            .as_str()
            .unwrap_or_default()
            .contains("fixed constraint"),
        "the refusal names the constraint: {moved}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "a fixed line stays put: {q}"
    );

    // The panel edits the current selection, which the command's completion
    // cleared; pick the line again to reach the same refusal through the
    // panel's own commit.
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    app.refresh_properties();
    let before = app.command_line.history.len();
    let _ = app.update(crate::app::Message::Prop(PropMsg::GeomInput {
        field: "start_x",
        value: "5".to_owned(),
    }));
    let _ = app.update(crate::app::Message::Prop(PropMsg::GeomCommit("start_x")));
    let refusal: Vec<_> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(
        refusal.iter().any(|text| text.contains("fixed constraint")),
        "the panel says why it ignored the edit: {refusal:?}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "the refused panel edit left the line put: {q}"
    );
}

/// A fixed object holds the whole selection: the free object is not moved
/// alone and the command is reported as refused.
#[test]
fn a_move_holds_the_whole_selection_when_one_object_is_fixed() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 20,0 30,0"}"#);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handles: Vec<String> = q["entities"]
        .as_array()
        .expect("two lines")
        .iter()
        .map(|entity| entity["handle"].as_str().expect("handle").to_owned())
        .collect();
    assert_eq!(handles.len(), 2, "{q}");
    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{}"]}}"#,
        handles[0]
    ));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{}","{}"]}}"#,
        handles[0], handles[1]
    ));
    let moved = app.automation_op(r#"{"op":"run","cmd":"MOVE 0,0,0 5,5,0"}"#);
    assert_eq!(moved["ok"], json!(false), "{moved}");
    assert!(
        moved["error"]
            .as_str()
            .unwrap_or_default()
            .contains("fixed constraint"),
        "the refusal names the constraint: {moved}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let placed = [((0.0, 0.0), (10.0, 0.0)), ((20.0, 0.0), (30.0, 0.0))];
    for (entity, (start, end)) in q["entities"]
        .as_array()
        .expect("two lines")
        .iter()
        .zip(placed)
    {
        assert!(
            stays(line_point(entity, "start"), start) && stays(line_point(entity, "end"), end),
            "neither line left its place: {q}"
        );
    }
}

/// Bounds alignment moves whole objects, so it answers the same refusal.
#[test]
fn a_fixed_entity_resists_bounds_alignment() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 20,0 30,0"}"#);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handles: Vec<String> = q["entities"]
        .as_array()
        .expect("two lines")
        .iter()
        .map(|entity| entity["handle"].as_str().expect("handle").to_owned())
        .collect();
    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{}"]}}"#,
        handles[0]
    ));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");
    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{}","{}"]}}"#,
        handles[0], handles[1]
    ));

    let aligned = app.automation_op(r#"{"op":"run","cmd":"ALIGNLEFT"}"#);
    assert_eq!(aligned["ok"], json!(false), "{aligned}");
    assert!(
        aligned["error"]
            .as_str()
            .unwrap_or_default()
            .contains("fixed constraint"),
        "the refusal names the constraint: {aligned}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let placed = [((0.0, 0.0), (10.0, 0.0)), ((20.0, 0.0), (30.0, 0.0))];
    for (entity, (start, end)) in q["entities"]
        .as_array()
        .expect("two lines")
        .iter()
        .zip(placed)
    {
        assert!(
            stays(line_point(entity, "start"), start) && stays(line_point(entity, "end"), end),
            "neither line left its place: {q}"
        );
    }
}

/// The panel's boolean and choice rows that reshape a curve answer the same
/// refusal as its numeric rows.
#[test]
fn a_fixed_curve_resists_a_boolean_and_a_choice() {
    use document::entities::{Polyline2D, Spline, Vertex2D};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut polyline = Polyline2D::new();
    polyline
        .vertices
        .push(Vertex2D::new(Vector3::new(0.0, 0.0, 0.0)));
    polyline
        .vertices
        .push(Vertex2D::new(Vector3::new(10.0, 0.0, 0.0)));
    let polyline_handle = app
        .commit_entity_handle(document::EntityType::Polyline2D(Box::new(polyline)))
        .expect("the polyline commits");
    let mut spline = Spline::new();
    spline.control_points = vec![
        Vector3::new(0.0, 5.0, 0.0),
        Vector3::new(3.0, 8.0, 0.0),
        Vector3::new(6.0, 2.0, 0.0),
        Vector3::new(9.0, 5.0, 0.0),
    ];
    spline.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    spline.weights = vec![1.0; 4];
    let spline_handle = app
        .commit_entity_handle(document::EntityType::Spline(Box::new(spline.clone())))
        .expect("the spline commits");
    for handle in [polyline_handle, spline_handle] {
        app.automation_op(&format!(
            r#"{{"op":"select","handles":["{:X}"]}}"#,
            handle.value()
        ));
        let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
        assert_eq!(fixed["ok"], json!(true), "{fixed}");
    }

    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{:X}"]}}"#,
        polyline_handle.value()
    ));
    app.refresh_properties();
    let before = app.command_line.history.len();
    let _ = app.update(crate::app::Message::Prop(PropMsg::BoolToggle("pl2_closed")));
    let said: Vec<_> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(
        said.iter().any(|text| text.contains("fixed constraint")),
        "the Closed toggle says why it was ignored: {said:?}"
    );
    match app.tabs[app.active_tab]
        .scene
        .session.document
        .get_entity(polyline_handle)
    {
        Some(document::EntityType::Polyline2D(polyline)) => {
            assert!(!polyline.is_closed(), "the fixed polyline stayed open");
        }
        other => panic!("the polyline is still there: {other:?}"),
    }

    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{:X}"]}}"#,
        spline_handle.value()
    ));
    app.refresh_properties();
    let before = app.command_line.history.len();
    let _ = app.update(crate::app::Message::Prop(PropMsg::GeomChoiceChanged {
        field: "spline_method",
        value: "Control Vertices".to_owned(),
    }));
    let said: Vec<_> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(
        said.iter().any(|text| text.contains("fixed constraint")),
        "the Method choice says why it was ignored: {said:?}"
    );
    match app.tabs[app.active_tab]
        .scene
        .session.document
        .get_entity(spline_handle)
    {
        Some(document::EntityType::Spline(after)) => {
            assert_eq!(
                after.control_points, spline.control_points,
                "the fixed spline kept its points"
            );
        }
        other => panic!("the spline is still there: {other:?}"),
    }
}

/// A property write must not move a fixed entity, and must say why.
#[test]
fn a_fixed_entity_resists_a_property_write() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    let written = control(
        &mut app,
        json!({"op":"property","field":"start_x","value":5.0}),
    );
    assert_eq!(written["ok"], json!(false), "{written}");
    assert!(
        written["error"]
            .as_str()
            .unwrap_or_default()
            .contains("fixed constraint"),
        "the refusal names the constraint: {written}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "a fixed line stays put: {q}"
    );
}

/// A stretch that would move a fixed object is refused with the reason, and
/// the object keeps the coordinates it had.
#[test]
fn a_fixed_entity_resists_a_stretch() {
    use crate::command::CmdResult;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let printed = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handle = printed["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    let before = app.command_line.history.len();
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::StretchEntities {
        handles: vec![document::Handle::new(
            u64::from_str_radix(&handle, 16).unwrap(),
        )],
        whole: Vec::new(),
        areas: vec![crate::command::StretchArea::box_world(
            glam::DVec3::new(-1.0, -1.0, 0.0),
            glam::DVec3::new(11.0, 1.0, 0.0),
        )],
        excluded_points: Vec::new(),
        delta: glam::DVec3::new(0.0, 5.0, 0.0),
    }));
    app.drive_headless_task(task).unwrap();
    let said: Vec<_> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(
        said.iter().any(|text| text.contains("fixed constraint")),
        "the stretch says why it moved nothing: {said:?}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "a fixed line stays put through a stretch: {q}"
    );
}

/// A constraint command solves the whole network, so a command can move
/// geometry it never named. The completion says so and names the entity,
/// instead of leaving the operator to find the movement on the drawing.
#[test]
fn a_constraint_command_names_geometry_the_network_moves() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,50 10,50"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut short = None;
    for entity in drawn["entities"].as_array().expect("the two lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        if line_point(entity, "end").0 > 100.0 {
            long = Some(handle);
        } else {
            short = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let short = short.expect("the other line");
    // A span that no longer matches its line: the next solve has work to do,
    // and the line is not a participant of the constraint being added.
    app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::DistanceX,
            vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
            Some(DrivingValue::Literal(100.0)),
        );

    let before = app.command_line.history.len();
    let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddParametricConstraint {
        kind: ConstraintKind::Horizontal,
        refs: vec![ParametricRef::whole(short)],
        driving_param: None,
        label: "Horizontal constraint",
    }));
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    assert!(
        q["entities"].as_array().unwrap().iter().any(|entity| {
            (line_point(entity, "end").0 - line_point(entity, "start").0 - 100.0).abs() < 1e-6
        }),
        "the network corrected the line nobody named: {q}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {long}."
        )),
        "the completion names the line the network moved, and only it: {said:?}"
    );
}

/// The dedicated Horizontal command solves the same network, so it owes the
/// operator the same warning when the solve lands on geometry it never named.
#[test]
fn a_horizontal_command_names_geometry_the_network_moves() {
    use crate::command::{CmdResult, HorizontalConstraintSelection};
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,50 30,60"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the two lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        if line_point(entity, "end").0 > 100.0 {
            long = Some(handle);
        } else {
            slanted = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let slanted = slanted.expect("the slanted line");
    app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::DistanceX,
            vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
            Some(DrivingValue::Literal(100.0)),
        );

    let before = app.command_line.history.len();
    let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddHorizontalConstraint {
        kind: ConstraintKind::Horizontal,
        selection: HorizontalConstraintSelection::Reference(ParametricRef::whole(slanted)),
        direction: document::types::Vector3::new(1.0, 0.0, 0.0),
        label: "Horizontal",
    }));
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        said.contains(&"Horizontal constraint applied.".to_string()),
        "the command completes: {said:?}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {long}."
        )),
        "the dedicated command reports the line the network moved: {said:?}"
    );
}

/// A command that runs the solve for its own edit stays quiet about the
/// geometry that solve moves; the report belongs to constraint additions.
#[test]
fn a_move_command_does_not_report_geometry_the_solve_moves() {
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,50 30,60"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the two lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        if line_point(entity, "end").0 > 100.0 {
            long = Some(handle);
        } else {
            slanted = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let slanted = slanted.expect("the slanted line");
    let set = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::DistanceX,
        vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
        Some(DrivingValue::Literal(100.0)),
    );
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(slanted)],
        None,
    );

    app.automation_op(&format!(r#"{{"op":"select","handles":["{long:X}"]}}"#));
    let before = app.command_line.history.len();
    let moved = app.automation_op(r#"{"op":"run","cmd":"MOVE 0,0,0 0,10,0"}"#);
    assert_eq!(moved["ok"], json!(true), "{moved}");
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        !said
            .iter()
            .any(|text| text.contains("constraint network moved")),
        "a move command does not report the network's work: {said:?}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let levelled = q["entities"].as_array().unwrap().iter().any(|entity| {
        let start = line_point(entity, "start");
        let end = line_point(entity, "end");
        (start.1 - end.1).abs() < 1e-6 && (start.0 - end.0).abs() < 50.0
    });
    assert!(
        levelled,
        "the solve ran and levelled the slanted line the command never named: {q}"
    );
}

/// A converted dimensional constraint is enforced by the drag that moves its
/// participant, not by some later constraint command that happens to walk the
/// network. The span is back at its constrained value before the drag ends;
/// which end the solver holds is the separate datum question.
#[test]
fn a_converted_constraint_clamps_the_grip_that_moves_it() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let dimension = app.tabs[i].scene.add_entity(
        crate::modules::annotate::linear_dim::linear_dimension_entity(
            glam::DVec3::ZERO,
            glam::DVec3::new(40.0, 0.0, 0.0),
            glam::DVec3::new(20.0, 10.0, 0.0),
            glam::DVec3::X,
            None,
        ),
    );
    app.tabs[i]
        .scene
        .attach_dimension_association(dimension, vec![Some(line), Some(line)]);
    app.tabs[i].scene.select_entity(dimension, false);
    let _ = app.dispatch_command("DCCONVERTAPPLY");
    assert!(
        app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .is_some_and(|set| set
                .constraints
                .iter()
                .any(|constraint| constraint.kind == ConstraintKind::DistanceX)),
        "the dimension converts to a driving horizontal span"
    );

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,0,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    let (start, end) = (line_point(entity, "start"), line_point(entity, "end"));
    assert!(
        (end.0 - start.0 - 40.0).abs() < 1e-6,
        "the converted constraint holds the measured span through the drag itself: {q}"
    );
}

/// The same constraint holds when an axis relation owns the line's direction:
/// the drag cannot stretch the span the dimension owns either.
#[test]
fn a_converted_constraint_clamps_the_grip_that_moves_a_level_line() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    app.tabs[i]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
    let dimension = app.tabs[i].scene.add_entity(
        crate::modules::annotate::linear_dim::linear_dimension_entity(
            glam::DVec3::ZERO,
            glam::DVec3::new(40.0, 0.0, 0.0),
            glam::DVec3::new(20.0, 10.0, 0.0),
            glam::DVec3::X,
            None,
        ),
    );
    app.tabs[i]
        .scene
        .attach_dimension_association(dimension, vec![Some(line), Some(line)]);
    app.tabs[i].scene.select_entity(dimension, false);
    let _ = app.dispatch_command("DCCONVERTAPPLY");

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,10,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    let (start, end) = (line_point(entity, "start"), line_point(entity, "end"));
    assert!(
        (end.0 - start.0 - 40.0).abs() < 1e-6,
        "the converted constraint holds the span the drag cannot stretch: {q}"
    );
    assert!(
        (end.1 - start.1).abs() < 1e-6,
        "the level relation still holds after the drag: {q}"
    );
}

/// A created constraint's annotation is complete across a save: it measures
/// the span the constraint was given, and the written file carries the
/// anonymous block the live document leaves to the writer. Reopening resolves
/// the dimension back to model space.
#[test]
fn a_created_dimension_is_a_complete_record_across_a_save() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.automation_op(r#"{"op":"run","cmd":"LINE 700,200 700,240"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceY,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::new(700.0, 200.0, 0.0),
        second_point: glam::DVec3::new(700.0, 240.0, 0.0),
        location: glam::DVec3::new(740.0, 220.0, 0.0),
        axis: glam::DVec3::Y,
        direction: None,
        name: "d1".to_string(),
        expression: "40".to_string(),
        renamed: false,
        label: "Vertical distance constraint",
    }));
    app.drive_headless_task(task).unwrap();

    let set = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing has a constraint set");
    let id = set
        .constraints
        .iter()
        .find(|constraint| {
            matches!(&constraint.driving_param, Some(DrivingValue::Named(name)) if name == "d1")
        })
        .map(|constraint| constraint.id)
        .expect("the created constraint is driven by the name it was given");
    let dimension = set
        .dimensions
        .get(&id)
        .copied()
        .expect("the constraint drives a dimension");
    let record = |document: &document::Document| {
        let document::EntityType::Dimension(printed) = document
            .get_entity(dimension)
            .expect("the dimension is in the document")
        else {
            panic!("the constraint's dimension is a dimension");
        };
        (
            printed.base().actual_measurement,
            printed.base().block_name.clone(),
            printed.base().common.entity_mode,
        )
    };
    let (measured, block, mode) = record(&app.tabs[i].scene.session.document);
    assert!(
        (measured - 40.0).abs() < 1e-6,
        "the annotation measures the span the constraint was given: {measured}"
    );
    assert!(
        block.starts_with("*D"),
        "the live record names the annotation block it draws: {block:?}"
    );
    assert_eq!(
        mode,
        Some(2),
        "a dimension created in model space is a model-space record"
    );
    let live = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get(&block)
        .expect("the live document holds the block the dimension names");
    assert!(
        !live.entity_handles.is_empty(),
        "the live annotation block holds the exploded geometry"
    );

    // The document prepared the way a worker save prepares it before writing.
    let document = app.tabs[i].scene.document_for_save_with(crate::io::xref::strip_resolved_xref_content);
    let version = document.version;
    let prepared = crate::io::prepare_document_for_save(document, version);
    let bytes = document::DxfWriter::new(&prepared).write_to_vec().unwrap();
    let reopened = document::DxfReader::from_reader(std::io::Cursor::new(bytes))
        .unwrap()
        .read()
        .unwrap();
    let (saved_measured, saved_block, saved_mode) = record(&reopened);
    assert!(
        (saved_measured - 40.0).abs() < 1e-6,
        "the measured span survives the save: {saved_measured}"
    );
    assert!(
        saved_block.starts_with("*D"),
        "the save bakes the annotation block: {saved_block:?}"
    );
    assert_eq!(
        saved_mode,
        Some(2),
        "reopening resolves the dimension to model space"
    );
    let annotation = reopened
        .block_records
        .get(&saved_block)
        .expect("the baked block is in the reopened document");
    assert!(
        !annotation.entity_handles.is_empty(),
        "the annotation block holds the exploded geometry"
    );
}

/// A dimensional constraint added by the constraint command owns the span its
/// value names, so the grip that moves one of its participants is clamped by
/// that drag rather than by whatever constraint command walks the network next.
/// Which end the solver holds is the separate datum question.
#[test]
fn a_created_constraint_clamps_the_grip_that_moves_it() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let constraint = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing has a constraint set")
        .constraints
        .iter()
        .find(|constraint| constraint.kind == ConstraintKind::DistanceX)
        .expect("the command added a horizontal span");
    // The form the clamp keys on: one entity's own two point markers, driven by a
    // named value, and enabled.
    assert_eq!(constraint.refs.len(), 2, "both ends are the participants");
    assert!(
        constraint
            .refs
            .iter()
            .all(|reference| reference.entity == line && reference.marker.is_some()),
        "and they are markers of the line the command was aimed at: {:?}",
        constraint.refs
    );
    assert!(
        constraint.enabled && constraint.driving_param.is_some(),
        "and it is the driving one: {:?}",
        constraint.driving_param
    );
    let span = |app: &OpenCADStudio| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(entity) = document.get_entity(line).unwrap() else {
            unreachable!("the participant is still a line");
        };
        entity.end.x - entity.start.x
    };
    assert!(
        (span(&app) - 100.0).abs() < 1e-6,
        "the value the constraint names sizes the line it was drawn on: {}",
        span(&app)
    );

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,10,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    let (start, end) = (line_point(entity, "start"), line_point(entity, "end"));
    assert!(
        (end.1 - 10.0).abs() < 1e-3,
        "the drag still moved the end off the axis it was aimed at: {q}"
    );
    assert!(
        (end.0 - start.0 - 100.0).abs() < 1e-6,
        "and the created constraint holds its own span through the drag: {q}"
    );
}

/// The clamp belongs to the constraint, not to the geometry it once sized: once
/// the constraint is deleted, the same grip on the same line answers to the
/// point it is dragged to. The line keeps the length it had at the delete — a
/// constraint going away does not resize what it was holding — but holding it
/// any further would leave the line unresizable by any editing route.
#[test]
fn a_deleted_constraint_stops_clamping_the_grip_that_moved_it() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let id = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing has a constraint set")
        .constraints
        .iter()
        .find(|constraint| constraint.kind == ConstraintKind::DistanceX)
        .expect("the command added a horizontal span")
        .id;
    let span = |app: &OpenCADStudio| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(entity) = document.get_entity(line).unwrap() else {
            unreachable!("the participant is still a line");
        };
        entity.end.x - entity.start.x
    };
    assert!(
        (span(&app) - 100.0).abs() < 1e-6,
        "the constraint is live, and sizing the line, before the delete: {}",
        span(&app)
    );

    app.delete_parametric_constraint(id);
    assert!(
        (span(&app) - 100.0).abs() < 1e-6,
        "the delete leaves the line at the constrained length it had, not the one it was drawn at: {}",
        span(&app)
    );

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,10,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    let end = line_point(entity, "end");
    assert!(
        (end.0 - 80.0).abs() < 1e-3,
        "the deleted constraint no longer holds the line out to its own span: {q}"
    );
    assert!(
        (end.1 - 10.0).abs() < 1e-3,
        "and the end sits at the point the grip was released on: {q}"
    );
}

/// The delete command works on the selection: every constraint naming geometry in
/// the selection goes, and the constraints on geometry outside it are untouched.
/// Here the second line keeps its constraint and its size, while the constraint
/// removed from the first line stops clamping the next grip drag, which lands
/// where it is released rather than at the span the command deleted.
#[test]
fn the_delete_command_frees_the_grip_it_clamped() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    // A second line the selection will not touch, sized by its own constraint: the
    // command's reach is the selection, so this one has to survive.
    app.automation_op(r#"{"op":"run","cmd":"LINE 200,0 240,0"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let other = drawn["entities"]
        .as_array()
        .expect("two lines drawn")
        .iter()
        .find(|entity| entity["handle"].as_str() != Some(handle.as_str()))
        .map(|entity| {
            document::Handle::new(
                u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
            )
        })
        .expect("the second line");
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(other, 0),
        second: ParametricRef::point(other, 1),
        first_point: glam::DVec3::new(200.0, 0.0, 0.0),
        second_point: glam::DVec3::new(240.0, 0.0, 0.0),
        location: glam::DVec3::new(220.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d2".to_string(),
        expression: "60".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let span = |app: &OpenCADStudio, target: document::Handle| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(entity) = document.get_entity(target).unwrap() else {
            unreachable!("the participant is still a line");
        };
        entity.end.x - entity.start.x
    };
    assert!(
        (span(&app, line) - 100.0).abs() < 1e-6,
        "the constraint sizes the line before the command runs: {}",
        span(&app, line)
    );
    assert!(
        (span(&app, other) - 60.0).abs() < 1e-6,
        "and the other line is sized by its own constraint: {}",
        span(&app, other)
    );
    // Each constraint drew its own dimension and named its own parameter, so the
    // command's cleanup has something of both to remove — and something to spare.
    let (deleted_dimension, surviving_dimension) = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the drawing keeps its constraint set");
        let dimension = |entity: document::Handle| {
            set.constraints
                .iter()
                .filter(|constraint| constraint.refs.iter().any(|r| r.entity == entity))
                .find_map(|constraint| set.dimensions.get(&constraint.id).copied())
                .expect("a dimensional constraint draws a dimension")
        };
        (dimension(line), dimension(other))
    };
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1")
            && app.tabs[i].scene.named_parameters().contains("d2"),
        "both constraints drive a named parameter"
    );
    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("DELCONSTRAINT");
    assert!(
        (span(&app, line) - 100.0).abs() < 1e-6,
        "the command leaves the line the length the constraint had set: {}",
        span(&app, line)
    );
    let survivors = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing keeps its constraint set")
        .constraints
        .clone();
    assert_eq!(
        survivors.len(),
        1,
        "the constraint on the line outside the selection is the only survivor"
    );
    assert!(
        survivors
            .iter()
            .all(|constraint| constraint.refs.iter().all(|r| r.entity == other)),
        "and it is that line's own constraint"
    );
    assert!(
        (span(&app, other) - 60.0).abs() < 1e-6,
        "and the surviving constraint still sizes its line: {}",
        span(&app, other)
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(surviving_dimension)
            .is_some(),
        "the dimension the untouched constraint draws is not deleted with the other line's"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d2"),
        "and its parameter is still defined, because the constraint that reads it is still there"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(deleted_dimension)
            .is_none(),
        "and the deleted constraint's dimension goes with it"
    );
    assert!(
        !app.tabs[i].scene.named_parameters().contains("d1"),
        "and its parameter goes too, since nothing reads it any more"
    );

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,10,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = q["entities"]
        .as_array()
        .expect("the read returns the drawn lines")
        .iter()
        .find(|row| row["handle"].as_str() == Some(handle.as_str()))
        .expect("the dragged line is still in the read");
    let end = line_point(entity, "end");
    assert!(
        (end.0 - 80.0).abs() < 1e-3,
        "and no deleted constraint holds the line out to its old span: {q}"
    );
    assert!(
        (end.1 - 10.0).abs() < 1e-3,
        "and the end sits at the point the grip was released on: {q}"
    );
}

/// Erasing geometry takes the constraints that named it, and with them the
/// dimension each constraint drew and the parameter it declared: leaving either
/// behind would draw a measurement over nothing and keep a name alive that
/// nothing reads.
#[test]
fn erasing_a_constrained_line_takes_its_constraint_and_its_dimension() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let dimension = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find_map(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    };
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "and declares a parameter"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(dimension).is_some(),
        "and the dimension it draws is in the drawing"
    );

    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("ERASE");

    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_none(),
        "the line is erased"
    );
    let (left, remembered) = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .map_or((0, 0), |set| (set.constraints.len(), set.dimensions.len()));
    assert_eq!(left, 0, "the constraint goes with the geometry it sized");
    assert_eq!(
        remembered, 0,
        "and the set stops pointing at the dimension it no longer has"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(dimension).is_none(),
        "and its dimension is not left drawn with no geometry to measure"
    );
    assert!(
        !app.tabs[i].scene.named_parameters().contains("d1"),
        "and the parameter it declared is not left behind for nothing to read"
    );

    app.automation_op(r#"{"op":"undo"}"#);
    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_some(),
        "undo brings the line back"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(dimension).is_some(),
        "with the dimension its constraint drew"
    );
    let (restored, remembered_again) = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .map_or((0, None), |set| {
            (
                set.constraints.len(),
                set.dimensions.values().copied().next(),
            )
        });
    assert_eq!(restored, 1, "and the constraint that sized it");
    assert_eq!(
        remembered_again,
        Some(dimension),
        "pointing again at the dimension it draws"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "and the parameter it declared"
    );
}

/// Erasing one of two lines that share a named parameter leaves the parameter
/// alone: the constraint on the line outside the selection still drives it, so
/// the purge must not read the name from the deleted constraint alone.
#[test]
fn erasing_one_of_two_lines_that_share_a_parameter_keeps_the_parameter() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    fn constrained(
        app: &mut OpenCADStudio,
        line: document::Handle,
        x: f64,
        name: &str,
        size: f64,
    ) -> document::Handle {
        let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::new(x, 0.0, 0.0),
            second_point: glam::DVec3::new(x + 40.0, 0.0, 0.0),
            location: glam::DVec3::new(x + 20.0, -10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: name.to_string(),
            expression: size.to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();
        let set = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find(|constraint| {
                matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(driven)) if driven == name
                )
            })
            .and_then(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    }

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let first = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        [0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&first, 16).unwrap());
    let deleted_dimension = constrained(&mut app, line, 0.0, "d1", 100.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 200,0 240,0"}"#);
    let other = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        .as_array()
        .expect("the read returns both lines")
        .iter()
        .find_map(|row| row["handle"].as_str().filter(|handle| **handle != first))
        .map(|handle| document::Handle::new(u64::from_str_radix(handle, 16).unwrap()))
        .expect("the second line has its own handle");
    let survivor_dimension = constrained(&mut app, other, 200.0, "d2", 60.0);
    // Adding or renaming rejects a duplicate, so sharing arises from loaded
    // data or from a block set naming a drawing-level parameter.
    {
        let scene = &mut app.tabs[i].scene;
        let set = scene
            .session.parametric_constraints
            .iter_mut()
            .find(|set| set.scope == ParametricScope::ModelSpace)
            .expect("the model-space set");
        let survivor = set
            .constraints
            .iter_mut()
            .find(|constraint| constraint.refs.iter().all(|r| r.entity == other))
            .expect("the second line's constraint");
        survivor.driving_param = Some(DrivingValue::Named("d1".to_string()));
        scene.named_parameters_mut().remove("d2");
    }
    let shared = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the model-space set")
        .constraints
        .iter()
        .find(|constraint| constraint.refs.iter().all(|r| r.entity == other))
        .and_then(|constraint| match &constraint.driving_param {
            Some(DrivingValue::Named(name)) => Some(name.clone()),
            _ => None,
        });
    assert_eq!(
        shared.as_deref(),
        Some("d1"),
        "both constraints drive d1 before the command runs"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "and d1 is defined before the command runs"
    );

    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("ERASE");

    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_none(),
        "the selected line is erased"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "the shared parameter stays, because the line outside the selection still drives it"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(deleted_dimension)
            .is_none(),
        "the erased line's dimension goes with it"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(survivor_dimension)
            .is_some(),
        "and the surviving line keeps the dimension it draws"
    );
    let survivors = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing keeps its constraint set")
        .constraints
        .clone();
    assert_eq!(
        survivors.len(),
        1,
        "only the second line's constraint stays"
    );
    assert!(
        survivors.iter().all(|constraint| {
            constraint.refs.iter().all(|r| r.entity == other)
                && matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(name)) if name == "d1"
                )
        }),
        "and it is the one that still drives the shared parameter"
    );
}

/// The dimension a constraint draws belongs to the constraint, not to the
/// user's layers: locking its layer does not keep it drawn over a line that is
/// gone.
#[test]
fn a_locked_layer_does_not_strand_the_dimension_of_an_erased_line() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricRef, ParametricScope, DYNAMIC_DIMENSION_LAYER,
    };

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let dimension = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find_map(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    };
    let dimension_layer = app.tabs[i]
        .scene
        .session.document
        .get_entity(dimension)
        .map(|entity| entity.common().layer.clone())
        .expect("the dimension is in the drawing");
    assert!(
        dimension_layer.eq_ignore_ascii_case(DYNAMIC_DIMENSION_LAYER),
        "the constraint draws its dimension on its own layer"
    );
    app.tabs[i]
        .scene
        .session.document
        .layers
        .get_mut(DYNAMIC_DIMENSION_LAYER)
        .expect("the constraint's layer exists")
        .lock();
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .layers
            .get(DYNAMIC_DIMENSION_LAYER)
            .is_some_and(|layer| layer.is_locked()),
        "and that layer is locked"
    );

    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("ERASE");

    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_none(),
        "the line is erased"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(dimension).is_none(),
        "and its dimension goes too, though its own layer is locked"
    );
}

/// The delete's cleanup drops a parameter only when nothing left reads it. Two
/// constraints share one name here, so the name offered by the deleted
/// constraint has to be checked against the surviving constraint, not only
/// against the one being removed.
#[test]
fn the_delete_command_keeps_a_parameter_a_surviving_constraint_still_drives() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    fn constrained(
        app: &mut OpenCADStudio,
        line: document::Handle,
        x: f64,
        name: &str,
        size: f64,
    ) -> document::Handle {
        let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::new(x, 0.0, 0.0),
            second_point: glam::DVec3::new(x + 40.0, 0.0, 0.0),
            location: glam::DVec3::new(x + 20.0, -10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: name.to_string(),
            expression: size.to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();
        let set = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find(|constraint| {
                matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(driven)) if driven == name
                )
            })
            .and_then(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    }

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let first = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        [0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&first, 16).unwrap());
    let deleted_dimension = constrained(&mut app, line, 0.0, "d1", 100.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 200,0 240,0"}"#);
    let other = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        .as_array()
        .expect("the read returns both lines")
        .iter()
        .find_map(|row| row["handle"].as_str().filter(|handle| **handle != first))
        .map(|handle| document::Handle::new(u64::from_str_radix(handle, 16).unwrap()))
        .expect("the second line has its own handle");
    let survivor_dimension = constrained(&mut app, other, 200.0, "d2", 60.0);
    // Both constraints name the same parameter. Adding or renaming rejects a
    // duplicate, so sharing arises from loaded data or from a block set naming
    // a drawing-level parameter; the cleanup has to notice it, because the name
    // comes from the deleted constraint while a constraint outside the
    // selection still drives it.
    {
        let scene = &mut app.tabs[i].scene;
        let set = scene
            .session.parametric_constraints
            .iter_mut()
            .find(|set| set.scope == ParametricScope::ModelSpace)
            .expect("the model-space set");
        let survivor = set
            .constraints
            .iter_mut()
            .find(|constraint| constraint.refs.iter().all(|r| r.entity == other))
            .expect("the second line's constraint");
        survivor.driving_param = Some(DrivingValue::Named("d1".to_string()));
        scene.named_parameters_mut().remove("d2");
    }
    let shared = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the model-space set")
        .constraints
        .iter()
        .find(|constraint| constraint.refs.iter().all(|r| r.entity == other))
        .and_then(|constraint| match &constraint.driving_param {
            Some(DrivingValue::Named(name)) => Some(name.clone()),
            _ => None,
        });
    assert_eq!(
        shared.as_deref(),
        Some("d1"),
        "both constraints drive d1 before the command runs"
    );
    assert!(
        !app.tabs[i].scene.named_parameters().contains("d2"),
        "and the parameter the setup retired is gone"
    );

    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("DELCONSTRAINT");

    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "the shared parameter stays, because the constraint outside the selection still drives it"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(deleted_dimension)
            .is_none(),
        "the deleted constraint's dimension still goes with it"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(survivor_dimension)
            .is_some(),
        "and the surviving constraint keeps the dimension it draws"
    );
    let survivors = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing keeps its constraint set")
        .constraints
        .clone();
    assert_eq!(
        survivors.len(),
        1,
        "only the second line's constraint stays"
    );
    assert!(
        survivors.iter().all(|constraint| {
            constraint.refs.iter().all(|r| r.entity == other)
                && matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(name)) if name == "d1"
                )
        }),
        "and it is the one that still drives the shared parameter"
    );
}

/// A constraint's dimension can be selected and erased on its own. The
/// constraint that sizes the line stays, but the set must stop pointing at the
/// handle that is gone, or a later block save rejects a dimension that is not
/// there.
#[test]
fn erasing_the_dimension_on_its_own_leaves_the_constraint_set_clean() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    fn constrained(
        app: &mut OpenCADStudio,
        line: document::Handle,
        y: f64,
        name: &str,
        expression: &str,
    ) -> document::Handle {
        let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::new(0.0, y, 0.0),
            second_point: glam::DVec3::new(40.0, y, 0.0),
            location: glam::DVec3::new(20.0, y - 10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: name.to_string(),
            expression: expression.to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();
        let set = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find(|constraint| {
                matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(driven)) if driven == name
                )
            })
            .and_then(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    }

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let first = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        [0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&first, 16).unwrap());
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,20 40,20"}"#);
    let other = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        .as_array()
        .expect("the read returns both lines")
        .iter()
        .find_map(|row| row["handle"].as_str().filter(|handle| **handle != first))
        .map(|handle| document::Handle::new(u64::from_str_radix(handle, 16).unwrap()))
        .expect("the second line has its own handle");
    let erased = constrained(&mut app, line, 0.0, "d1", "100");
    let kept = constrained(&mut app, other, 20.0, "d2", "60");
    assert!(
        app.tabs[i].scene.session.document.get_entity(erased).is_some()
            && app.tabs[i].scene.session.document.get_entity(kept).is_some(),
        "both dimensions are drawn before one is erased"
    );

    app.tabs[i].scene.select_entity(erased, false);
    let _ = app.dispatch_command("ERASE");

    assert!(
        app.tabs[i].scene.session.document.get_entity(erased).is_none(),
        "the dimension goes when it is erased on its own"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_some()
            && app.tabs[i].scene.session.document.get_entity(other).is_some(),
        "the lines it measured stay"
    );
    let (constraints, remembered) = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the set stays");
        (
            set.constraints.len(),
            set.dimensions.values().copied().collect::<Vec<_>>(),
        )
    };
    assert_eq!(constraints, 2, "and so do the constraints that size them");
    assert_eq!(
        remembered,
        vec![kept],
        "the set stops pointing at the dimension that is gone and keeps the other"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1")
            && app.tabs[i].scene.named_parameters().contains("d2"),
        "and the parameters those constraints still read are kept"
    );

    app.automation_op(r#"{"op":"undo"}"#);
    assert!(
        app.tabs[i].scene.session.document.get_entity(erased).is_some(),
        "undo brings the erased dimension back"
    );
    let restored = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the set stays");
        set.dimensions.values().copied().collect::<Vec<_>>()
    };
    assert_eq!(
        restored.len(),
        2,
        "and the set points at both dimensions again"
    );
    assert!(
        restored.contains(&erased) && restored.contains(&kept),
        "the restored one and the one that never left"
    );
}

/// Auto-constraining a selection adds constraints the same way, so its
/// completion reports the geometry its solve moves outside the selection.
#[test]
fn auto_coincident_names_geometry_the_network_moves() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,80"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,200 30,210"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut upright = None;
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the three lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        let end = line_point(entity, "end");
        if end.0 > 100.0 {
            long = Some(handle);
        } else if end.0.abs() < 1e-6 {
            upright = Some(handle);
        } else {
            slanted = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let upright = upright.expect("the upright line");
    let slanted = slanted.expect("the slanted line");
    let set = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::DistanceX,
        vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
        Some(DrivingValue::Literal(100.0)),
    );
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(slanted)],
        None,
    );

    let before = app.command_line.history.len();
    let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddAutoCoincidentConstraints {
        handles: vec![long, upright],
    }));
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        said.iter()
            .any(|text| text.contains("coincident constraint(s) applied.")),
        "the command completes: {said:?}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {slanted}."
        )),
        "the completion names the line the network moved, and only it: {said:?}"
    );
}

/// The parallel command applies a follow-up result of its own once its second
/// line is placed. That result must not swallow the report the constraint
/// addition just queued.
#[test]
fn a_parallel_command_names_geometry_the_network_moves() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 100,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,20 100,40"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,200 30,210"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the three lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        if line_point(entity, "end").1 > 100.0 {
            slanted = Some(handle);
        }
    }
    let slanted = slanted.expect("the far slanted line");
    app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(slanted)],
            None,
        );

    let before = app.command_line.history.len();
    let _ = app.automation_op(r#"{"op":"run","cmd":"DCALIGNED"}"#);
    let _ = app.feed_active_cmd("2L");
    let _ = app.feed_active_cmd("50,0");
    let _ = app.feed_active_cmd("50,30");
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        said.iter()
            .any(|text| text.contains("Specify dimension line location")),
        "the command reaches its own placement prompt: {said:?}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {slanted}."
        )),
        "the completion names the line the network moved, and only it: {said:?}"
    );
}

/// The inference command adds constraints without a result, so it drains its
/// own report instead of leaving it for a later command to print.
#[test]
fn auto_constrain_names_geometry_the_network_moves() {
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,80"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,200 30,210"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut upright = None;
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the three lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        let end = line_point(entity, "end");
        if end.0 > 100.0 {
            long = Some(handle);
        } else if end.0.abs() < 1e-6 {
            upright = Some(handle);
        } else {
            slanted = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let upright = upright.expect("the upright line");
    let slanted = slanted.expect("the slanted line");
    let set = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::DistanceX,
        vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
        Some(DrivingValue::Literal(100.0)),
    );
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(slanted)],
        None,
    );

    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{long:X}","{upright:X}"]}}"#
    ));
    let before = app.command_line.history.len();
    let inferred = app.automation_op(r#"{"op":"run","cmd":"AUTOCONSTRAIN"}"#);
    assert_eq!(inferred["ok"], json!(true), "{inferred}");
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        said.iter()
            .any(|text| text.contains("constraint(s) applied")),
        "the command completes: {said:?}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {slanted}."
        )),
        "the completion names the line the network moved, and only it: {said:?}"
    );
}
