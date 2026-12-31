//! Constraint commands and the geometry they drive.

use super::*;

/// CPCONSTRAINT's point pick resolves against the addressable points in
/// the drawing, exactly: a line endpoint fed as a world point is taken,
/// while the centre of the very circle being constrained is not (the
/// target is excluded from its own pick, and nothing else is there). The
/// audit read the second case as "a snap the drawing plainly has is
/// invisible" after feeding the circle's own centre.
#[test]
fn a_center_point_constraint_resolves_an_exact_endpoint_and_refuses_the_targets_own_centre() {
    use crate::scene::parametric_constraints::ParametricScope;
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 5,5 2"}));
    let circle = request(&mut app, json!({"op":"query","type":"Circle"}))["entities"][0]
        ["handle"]
        .as_str()
        .unwrap()
        .to_string();
    let constraints = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map_or(0, |set| set.constraints.len())
    };

    request(&mut app, json!({"op":"run","cmd":"CPCONSTRAINT"}));
    request(
        &mut app,
        json!({"op":"input","kind":"selection","handles":[&circle]}),
    );
    request(&mut app, json!({"op":"input","kind":"enter"}));
    let r = request(
        &mut app,
        json!({"op":"input","kind":"point","point":[5,5,0]}),
    );
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["error"]
            .as_str()
            .unwrap_or("")
            .contains("didn't land on a point"),
        "{r}"
    );
    assert_eq!(
        constraints(&app),
        0,
        "the target's own centre is not a point pick"
    );

    request(&mut app, json!({"op":"run","cmd":"CPCONSTRAINT"}));
    request(
        &mut app,
        json!({"op":"input","kind":"selection","handles":[&circle]}),
    );
    request(&mut app, json!({"op":"input","kind":"enter"}));
    let r = request(
        &mut app,
        json!({"op":"input","kind":"point","point":[0,0,0]}),
    );
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        constraints(&app),
        1,
        "the line's endpoint is a point pick; history: {:?}",
        app.command_line
            .history
            .iter()
            .map(|e| e.text.clone())
            .collect::<Vec<_>>()
    );
}

/// A snap is a cursor measurement: it answers for a point the pointer can
/// stand on. Asked about a point outside the viewport it used to run the
/// aperture test against a pixel far off the canvas and answer with a
/// snap somewhere else entirely — the live session answered `Center` at
/// `(0,0)` for a query at `(5,0)`. It now says the point is not in view.
#[test]
fn a_snap_outside_the_viewport_is_reported_as_such() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 5"}));
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1200.0, 900.0);
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(-1.0, -1.0, 0.0),
        glam::DVec3::new(1.0, 1.0, 0.0),
        1200.0 / 900.0,
    );

    let r = request(&mut app, json!({"op":"snap","point":[5.0,0.0,0.0]}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["snap"], json!(null), "no measurement off-screen: {r}");
    assert_eq!(r["reason"], "point_outside_viewport", "{r}");

    let r = request(&mut app, json!({"op":"snap","point":[0.0,0.0,0.0]}));
    assert_ne!(r["snap"], json!(null), "in-view snaps still answer: {r}");
    assert_eq!(r.get("reason"), None, "{r}");
}

#[test]
fn snap_inside_entered_viewport_projects_the_model_point_in_its_own_frame() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 7600000,5500000 7600010,5500000"}));
    let i = app.active_tab;
    let res = request(&mut app, json!({
        "op":"viewport_create","layout":"Layout1","rect":[20,20,220,140],
        "model_center":[7600000,5500000],"scale":1.0
    }));
    assert_eq!(res["ok"], true, "{res}");
    let handle = document::Handle::new(
        u64::from_str_radix(res["result"]["handle"].as_str().unwrap(), 16).unwrap(),
    );
    let scene = &mut app.tabs[i].scene;
    scene.set_current_layout("Layout1".to_owned());
    scene.selection.borrow_mut().view.vp_size = (1200.0, 900.0);
    scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::ZERO,
        glam::DVec3::new(240.0, 160.0, 0.0),
        1200.0 / 900.0,
    );
    scene.session.active_viewport = Some(handle);
    app.snapper.snap_enabled = true;
    app.snapper.enabled.insert(crate::snap::SnapType::Endpoint);
    let hit = request(&mut app, json!({"op":"snap","point":[7600000,5500000,0]}));
    assert_eq!(hit["snap"], "Endpoint", "{hit}");
    assert_eq!(hit["world"], json!([7600000.0,5500000.0,0.0]));
    let off = request(&mut app, json!({"op":"snap","point":[7600500,5500000,0]}));
    assert_eq!(off["reason"], "point_outside_viewport", "{off}");
}

/// EDCONSTRAINT takes four point picks and only resolves them on the
/// fourth, so a point that "is accepted" at picks one to three has not
/// been judged yet. Exact endpoints go through; a point that is not an
/// addressable point is refused when the fourth arrives.
#[test]
fn equal_distance_judges_its_points_on_the_fourth_pick() {
    use crate::scene::parametric_constraints::ParametricScope;
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
    let constraints = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map_or(0, |set| set.constraints.len())
    };

    request(&mut app, json!({"op":"run","cmd":"EDCONSTRAINT"}));
    for point in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 5.0, 0.0]] {
        let r = request(&mut app, json!({"op":"input","kind":"point","point":point}));
        assert_eq!(r["ok"], true, "picks 1-3 are not judged yet: {r}");
    }
    assert_eq!(
        constraints(&app),
        0,
        "nothing is judged before the fourth pick"
    );
    let r = request(
        &mut app,
        json!({"op":"input","kind":"point","point":[10.0,5.0,0.0]}),
    );
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        constraints(&app),
        1,
        "four exact endpoints make the constraint"
    );

    request(&mut app, json!({"op":"run","cmd":"EDCONSTRAINT"}));
    for point in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 5.0, 0.0]] {
        request(&mut app, json!({"op":"input","kind":"point","point":point}));
    }
    let r = request(
        &mut app,
        json!({"op":"input","kind":"point","point":[5.0,2.0,0.0]}),
    );
    assert_eq!(
        r["ok"], false,
        "a point on nothing is refused at the fourth: {r}"
    );
    assert_eq!(constraints(&app), 1);
}

/// A constraint handed a live selection set applies to it. The umbrella
/// dispatches the type while the picks are still in place, so `Equal`
/// must take the set rather than drop it and ask for first and second
/// objects again; with nothing selected it still opens its own prompt.
#[test]
fn equal_constraint_takes_a_live_selection_set() {
    use crate::scene::parametric_constraints::ParametricScope;
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 4,5"}));
    let handles: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))
        ["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(handles.len(), 2);
    let constraints = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map_or(0, |set| set.constraints.len())
    };
    let line_length = |app: &OpenCADStudio, handle: &str| {
        let document::EntityType::Line(line) = app.tabs[app.active_tab]
            .scene
            .session.document
            .get_entity(document::Handle::new(
                u64::from_str_radix(handle, 16).unwrap(),
            ))
            .unwrap()
        else {
            panic!("expected a line");
        };
        (line.end - line.start).length()
    };

    let selected = request(
        &mut app,
        json!({"op":"select","handles":[&handles[0],&handles[1]]}),
    );
    assert_eq!(selected["ok"], true, "{selected}");
    let run = request(&mut app, json!({"op":"run","cmd":"GEOMCONSTRAINT E"}));
    assert_eq!(run["ok"], true, "{run}");
    assert_eq!(
        constraints(&app),
        1,
        "the live set makes the constraint; history: {:?}",
        app.command_line
            .history
            .iter()
            .map(|e| e.text.clone())
            .collect::<Vec<_>>()
    );
    assert!(
        (line_length(&app, &handles[1]) - 10.0).abs() < 1e-6,
        "the second object takes the first's length"
    );

    request(&mut app, json!({"op":"select","clear":true}));
    let empty = request(&mut app, json!({"op":"run","cmd":"ECONSTRAINT"}));
    assert_eq!(empty["status"], "waiting_input", "{empty}");
    assert!(
        empty["state"]["command"]["prompt"]
            .as_str()
            .unwrap_or("")
            .contains("Select first object"),
        "{empty}"
    );
}

/// `geometry_revision` is the staleness signal for drawing content: a
/// selection, a cleared selection, an empty create or starting a command
/// must leave it alone, or a caller cannot tell "the operation moved
/// something" from "the operation was accepted". `REGEN` is the one
/// command that moves the underlying epoch on purpose — regenerating the
/// render caches is its whole contract — so it is pinned as the named
/// exception rather than silently absorbed.
#[test]
fn geometry_revision_moves_only_when_the_drawing_changes() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let handle = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]
        ["handle"]
        .as_str()
        .unwrap()
        .to_string();
    let revision = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.epochs.geometry_epoch;
    let mut moved: Vec<(&str, u64)> = Vec::new();
    let mut check = |app: &mut OpenCADStudio, label: &'static str, before: u64| {
        let after = revision(app);
        if after != before {
            moved.push((label, after));
        }
        after
    };

    let mut rev = revision(&app);
    request(&mut app, json!({"op":"select","handles":[&handle]}));
    rev = check(&mut app, "read-only select", rev);
    request(&mut app, json!({"op":"select","handles":[&handle]}));
    rev = check(&mut app, "repeated select", rev);
    request(&mut app, json!({"op":"select","clear":true}));
    rev = check(&mut app, "clearing the selection", rev);
    request(&mut app, json!({"op":"run","cmd":"REDRAW"}));
    rev = check(&mut app, "REDRAW", rev);
    request(&mut app, json!({"op":"entities_create","entities":[]}));
    rev = check(&mut app, "an empty create", rev);
    let started = request(&mut app, json!({"op":"start","cmd":"RECTANG"}));
    assert_eq!(started["status"], "waiting_input", "{started}");
    rev = check(&mut app, "starting a command", rev);
    request(&mut app, json!({"op":"input","kind":"enter"}));
    assert!(moved.is_empty(), "geometry_revision moved for: {moved:?}");

    request(&mut app, json!({"op":"run","cmd":"REGEN"}));
    assert_ne!(
        revision(&app),
        rev,
        "REGEN regenerates the render epoch by its own contract"
    );
}

/// `changes` names what the operation altered. A constraint whose
/// relation already holds leaves every referenced entity byte-identical,
/// and naming those "Modified" is what made the audit read a phantom
/// move out of `SYCONSTRAINT` and `TCONSTRAINT`; a real solve must still
/// be named.
#[test]
fn changes_names_only_entities_whose_geometry_moved() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let flat = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_string();
    request(&mut app, json!({"op":"select","handles":[&flat]}));
    let satisfied = request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
    assert_eq!(satisfied["ok"], true, "{satisfied}");
    assert_eq!(
        satisfied["changes"],
        json!([]),
        "the line was already horizontal, so nothing moved: {satisfied}"
    );

    request(&mut app, json!({"op":"select","clear":true}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 4,9"}));
    let sloped = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .find(|handle| handle != &flat)
        .unwrap();
    request(&mut app, json!({"op":"select","handles":[&sloped]}));
    let solved = request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
    assert_eq!(solved["ok"], true, "{solved}");
    assert!(
        solved["changes"].as_array().is_some_and(|changes| changes
            .iter()
            .any(|change| change["handle"] == sloped.as_str() && change["kind"] == "Modified")),
        "a line the solver levelled is named: {solved}"
    );
}

/// A pickfirst selection is the selection `GCHIDE`/`GCSHOW` must act on;
/// completing without touching it reports success for doing nothing.
#[test]
fn pickfirst_hide_and_show_apply_to_the_selected_constraint() {
    use crate::scene::parametric_constraints::ParametricScope;

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let handle = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]
        ["handle"]
        .as_str()
        .unwrap()
        .to_string();
    request(&mut app, json!({"op":"select","handles":[&handle]}));
    request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
    let id = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .and_then(|set| set.constraints.last())
        .map(|constraint| constraint.id)
        .expect("the horizontal constraint was created");
    assert!(app.tabs[app.active_tab]
        .scene
        .is_parametric_constraint_visible(ParametricScope::ModelSpace, id));

    let hidden = request(&mut app, json!({"op":"run","cmd":"GCHIDE"}));
    assert_eq!(hidden["ok"], true, "{hidden}");
    assert!(
        !app.tabs[app.active_tab]
            .scene
            .is_parametric_constraint_visible(ParametricScope::ModelSpace, id),
        "pickfirst GCHIDE hides the constraint on the selection: {hidden}"
    );

    let shown = request(&mut app, json!({"op":"run","cmd":"GCSHOW"}));
    assert_eq!(shown["ok"], true, "{shown}");
    assert!(
        app.tabs[app.active_tab]
            .scene
            .is_parametric_constraint_visible(ParametricScope::ModelSpace, id),
        "pickfirst GCSHOW shows it again: {shown}"
    );
}

/// The same pickfirst rule inside the definition editor, where the
/// constraint lives in the definition's own scope.
#[test]
fn pickfirst_hide_applies_inside_the_definition_editor() {
    use crate::scene::parametric_constraints::ParametricScope;

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "HIDE_ME",
        document::types::Vector3::ZERO,
        vec![document::EntityType::Line(
            document::entities::Line::from_points(
                document::types::Vector3::ZERO,
                document::types::Vector3::UNIT_X,
            ),
        )],
    );
    let definition = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("HIDE_ME")
        .unwrap()
        .handle;
    let reference = app.tabs[i]
        .scene
        .session.document
        .add_entity(document::EntityType::Insert(
            Box::new(document::entities::Insert::new("HIDE_ME", document::types::Vector3::ZERO)),
        ))
        .unwrap();
    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
    assert!(app.tabs[i].active_block_edit.is_some());
    let line = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("HIDE_ME")
        .unwrap()
        .entity_handles[0];
    request(
        &mut app,
        json!({"op":"select","handles":[format!("{:X}", line.value())]}),
    );
    request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
    let id = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::Block(definition))
        .and_then(|set| set.constraints.last())
        .map(|constraint| constraint.id)
        .expect("the horizontal constraint was created in the definition");
    assert!(app.tabs[i]
        .scene
        .is_parametric_constraint_visible(ParametricScope::Block(definition), id));

    let hidden = request(&mut app, json!({"op":"start","cmd":"GCHIDE"}));
    assert_eq!(hidden["ok"], true, "{hidden}");
    assert!(
        !app.tabs[i]
            .scene
            .is_parametric_constraint_visible(ParametricScope::Block(definition), id),
        "pickfirst GCHIDE inside the editor hides the definition constraint: {hidden}"
    );
}

/// `GCRESET` resets the constraint display of what it was given, not the
/// whole space: another line's hidden indicator stays hidden. With nothing
/// selected there is nothing to reset, so it refuses instead of quietly
/// restoring the whole drawing.
#[test]
fn gcreset_resets_only_the_selected_constraint_display() {
    use crate::scene::parametric_constraints::ParametricScope;

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
    let handles: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))
        ["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect();
    for handle in &handles {
        request(&mut app, json!({"op":"select","handles":[handle]}));
        request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
    }
    let ids: Vec<_> = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .unwrap()
        .constraints
        .iter()
        .map(|constraint| constraint.id)
        .collect();
    assert_eq!(ids.len(), 2);
    for handle in &handles {
        request(&mut app, json!({"op":"select","handles":[handle]}));
        request(&mut app, json!({"op":"run","cmd":"GCHIDE"}));
    }
    assert!(ids.iter().all(|id| !app.tabs[app.active_tab]
        .scene
        .is_parametric_constraint_visible(ParametricScope::ModelSpace, *id)));

    request(&mut app, json!({"op":"select","handles":[&handles[0]]}));
    request(&mut app, json!({"op":"run","cmd":"GCRESET"}));
    let scene = &app.tabs[app.active_tab].scene;
    assert!(
        scene.is_parametric_constraint_visible(ParametricScope::ModelSpace, ids[0]),
        "the selected constraint is shown again"
    );
    assert!(
        !scene.is_parametric_constraint_visible(ParametricScope::ModelSpace, ids[1]),
        "the unselected constraint stays hidden"
    );

    request(&mut app, json!({"op":"select","clear":true}));
    request(&mut app, json!({"op":"run","cmd":"GCRESET"}));
    assert!(
        !app.tabs[app.active_tab]
            .scene
            .is_parametric_constraint_visible(ParametricScope::ModelSpace, ids[1]),
        "no selection means no reset, so the remaining hidden indicator stays hidden"
    );
    let history = request(&mut app, json!({"op":"history"}));
    assert!(
        history["entries"].as_array().is_some_and(|entries| entries
            .iter()
            .any(|entry| entry["text"]
                .as_str()
                .is_some_and(|text| text.ends_with("No objects selected.")))),
        "the refusal says why nothing was reset: {history}"
    );

    request(&mut app, json!({"op":"run","cmd":"LINE 20,20 30,20"}));
    let bare = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .find(|handle| !handles.contains(handle))
        .unwrap();
    request(&mut app, json!({"op":"select","handles":[&bare]}));
    request(&mut app, json!({"op":"run","cmd":"GCRESET"}));
    let history = request(&mut app, json!({"op":"history"}));
    assert!(
        history["entries"].as_array().is_some_and(|entries| entries
            .iter()
            .any(|entry| entry["text"] == "No constraint indicators on the selection.")),
        "a selection with no constraints is not reported as a reset: {history}"
    );
}

/// A short constraint alias either applies what its prompt names or
/// refuses with a reason; it may not answer success while changing
/// nothing. A refused pick-first selection also leaves no command behind.
#[test]
fn constraint_aliases_act_on_the_selection_or_refuse() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,20 5"}));
    let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect();
    let circle = request(&mut app, json!({"op":"query","type":"Circle"}))["entities"][0]
        ["handle"]
        .as_str()
        .unwrap()
        .to_string();
    let constraints = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map(|set| {
                set.constraints
                    .iter()
                    .map(|constraint| constraint.kind)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };

    // Two lines form a collinear pair, so the alias applies it.
    request(
        &mut app,
        json!({"op":"select","handles":[&lines[0], &lines[1]]}),
    );
    let colinear = request(&mut app, json!({"op":"run","cmd":"LCONSTRAINT"}));
    assert_eq!(colinear["ok"], true, "{colinear}");
    assert!(
        constraints(&app).contains(&ConstraintKind::Colinear),
        "LCONSTRAINT constrains the two picked lines: {colinear}"
    );

    // One line has no normal partner to relate to: refuse.
    request(&mut app, json!({"op":"select","handles":[&lines[0]]}));
    let short_normal = request(&mut app, json!({"op":"run","cmd":"NRCONSTRAINT"}));
    assert_eq!(
        short_normal["ok"], false,
        "NRCONSTRAINT must refuse rather than report success with no change: {short_normal}"
    );
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "a refused pick-first selection leaves no command waiting"
    );

    // A line and a circle are a normal pair, so the alias applies it.
    request(
        &mut app,
        json!({"op":"select","handles":[&lines[0], &circle]}),
    );
    let normal = request(&mut app, json!({"op":"run","cmd":"NRCONSTRAINT"}));
    assert_eq!(normal["ok"], true, "{normal}");
    assert!(
        constraints(&app).contains(&ConstraintKind::Normal),
        "NRCONSTRAINT constrains the picked line and circle: {normal}"
    );

    // A single entity is all the midpoint alias needs to ask for its
    // point, and asking is not a silent completion.
    request(&mut app, json!({"op":"select","handles":[&lines[1]]}));
    let midpoint = request(&mut app, json!({"op":"run","cmd":"MPCONSTRAINT"}));
    assert_eq!(midpoint["status"], "waiting_input", "{midpoint}");
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
    app.tabs[app.active_tab].active_cmd = None;

    // Two objects are more than the point-on-curve alias can place a
    // point against, so it refuses instead of answering success.
    request(
        &mut app,
        json!({"op":"select","handles":[&lines[0], &circle]}),
    );
    let on_curve = request(&mut app, json!({"op":"run","cmd":"OCCONSTRAINT"}));
    assert_eq!(
        on_curve["ok"], false,
        "OCCONSTRAINT must refuse a two-object pick: {on_curve}"
    );
    assert!(app.tabs[app.active_tab].active_cmd.is_none());

    // The distance alias takes one object; two is a refusal.
    request(
        &mut app,
        json!({"op":"select","handles":[&lines[0], &lines[1]]}),
    );
    let distance = request(&mut app, json!({"op":"run","cmd":"DCONSTRAINT"}));
    assert_eq!(
        distance["ok"], false,
        "DCONSTRAINT must refuse two objects rather than report success: {distance}"
    );
    assert!(app.tabs[app.active_tab].active_cmd.is_none());

    // With nothing picked it asks for the objects instead.
    request(&mut app, json!({"op":"select","clear":true}));
    let distance_prompt = request(&mut app, json!({"op":"run","cmd":"DCONSTRAINT"}));
    assert_eq!(
        distance_prompt["status"], "waiting_input",
        "{distance_prompt}"
    );
    app.tabs[app.active_tab].active_cmd = None;

    // One object the distance alias cannot measure: refuse, and name the
    // objects it does accept.
    request(&mut app, json!({"op":"run","cmd":"POINT 5,5"}));
    let point = request(&mut app, json!({"op":"query","type":"Point"}))["entities"][0]
        ["handle"]
        .as_str()
        .unwrap()
        .to_string();
    request(&mut app, json!({"op":"select","handles":[&point]}));
    let unmeasurable = request(&mut app, json!({"op":"run","cmd":"DCONSTRAINT"}));
    assert_eq!(
        unmeasurable["ok"], false,
        "DCONSTRAINT must refuse an object it cannot measure: {unmeasurable}"
    );
    assert!(app.tabs[app.active_tab].active_cmd.is_none());

    // The perpendicular and tangent aliases also refuse a wrong count
    // instead of reporting success with nothing applied.
    for cmd in ["QCONSTRAINT", "TCONSTRAINT"] {
        request(&mut app, json!({"op":"select","handles":[&lines[0]]}));
        let refused = request(&mut app, json!({"op":"run","cmd":cmd}));
        assert_eq!(
            refused["ok"], false,
            "{cmd} must refuse one object: {refused}"
        );
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
    }

    // A refusal must not leave the symmetric command mid-flight.
    request(
        &mut app,
        json!({"op":"select","handles":[&lines[0], &lines[1]]}),
    );
    let symmetric = request(&mut app, json!({"op":"run","cmd":"SYCONSTRAINT"}));
    assert_eq!(symmetric["ok"], false, "{symmetric}");
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "a failed symmetric pick cancels the command instead of leaving it waiting: {symmetric}"
    );

    // A pair those two aliases cannot constrain at all: one line and one
    // point. The count is right, the objects are not.
    for cmd in ["QCONSTRAINT", "TCONSTRAINT"] {
        request(
            &mut app,
            json!({"op":"select","handles":[&point, &lines[0]]}),
        );
        let refused = request(&mut app, json!({"op":"run","cmd":cmd}));
        assert_eq!(
            refused["ok"], false,
            "{cmd} must refuse a pair it cannot constrain: {refused}"
        );
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "a failed {cmd} pick leaves no command waiting for another pick: {refused}"
        );
    }
}

/// `DCFORM` converts the selected dimensional constraint and the record
/// reads back the form it now uses; a selection without one is refused
/// rather than reported as a change.
#[test]
fn dcform_converts_the_selected_dimensional_constraint() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricRef, ParametricScope,
    };

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 40,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,10 10,10"}));
    let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect();
    let line = document::Handle::new(u64::from_str_radix(&lines[0], 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "40".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let dimension = *app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .and_then(|set| set.dimensions.values().next())
        .expect("the dimensional constraint created its dimension");
    assert!(
        !app.tabs[app.active_tab]
            .scene
            .dimension_is_annotational(dimension),
        "a new dimensional constraint starts in the dynamic form"
    );

    let record = |app: &mut OpenCADStudio| {
        request(app, json!({"op":"select","handles":[&lines[0]]}));
        let read = request(app, json!({"op":"get_selection"}));
        read["result"]["entities"][0]["constraints"].clone()
    };
    let dynamic = record(&mut app);
    assert_eq!(dynamic[0]["kind"], "Horizontal distance", "{dynamic}");
    assert_eq!(
        dynamic[0]["form"], "Dynamic",
        "the record names the form the dimension uses: {dynamic}"
    );

    let started = request(
        &mut app,
        json!({"op":"select","handles":[format!("{:X}", dimension.value())]}),
    );
    assert_eq!(started["ok"], true, "{started}");
    let started = request(&mut app, json!({"op":"run","cmd":"DCFORM"}));
    assert_eq!(started["status"], "waiting_input", "{started}");
    let converted = request(
        &mut app,
        json!({"op":"input","kind":"token","text":"Annotational"}),
    );
    assert_eq!(converted["ok"], true, "{converted}");
    assert!(
        app.tabs[app.active_tab].active_cmd.is_none(),
        "converting the selection finishes the command"
    );
    assert!(
        app.tabs[app.active_tab]
            .scene
            .dimension_is_annotational(dimension),
        "the selected constraint now uses the annotational form: {converted}"
    );
    // The conversion is one undo step; redo re-applies it.
    let undone = request(&mut app, json!({"op":"run","cmd":"UNDO"}));
    assert_eq!(undone["ok"], true, "{undone}");
    assert!(
        !app.tabs[app.active_tab]
            .scene
            .dimension_is_annotational(dimension),
        "UNDO restores the dynamic form: {undone}"
    );
    let redone = request(&mut app, json!({"op":"run","cmd":"REDO"}));
    assert_eq!(redone["ok"], true, "{redone}");
    assert!(
        app.tabs[app.active_tab]
            .scene
            .dimension_is_annotational(dimension),
        "REDO re-applies the annotational form: {redone}"
    );
    let annotational = record(&mut app);
    assert_eq!(annotational[0]["form"], "Annotational", "{annotational}");

    // Answering the same form again changes nothing and adds no history
    // step, so the UNDO that follows still reverts the real conversion.
    request(
        &mut app,
        json!({"op":"select","handles":[format!("{:X}", dimension.value())]}),
    );
    request(&mut app, json!({"op":"run","cmd":"DCFORM"}));
    let same = request(
        &mut app,
        json!({"op":"input","kind":"token","text":"Annotational"}),
    );
    assert_eq!(same["ok"], true, "{same}");
    let undone = request(&mut app, json!({"op":"run","cmd":"UNDO"}));
    assert!(
        !app.tabs[app.active_tab]
            .scene
            .dimension_is_annotational(dimension),
        "a repeated answer leaves no phantom undo step: {undone}"
    );
    request(&mut app, json!({"op":"run","cmd":"REDO"}));
    assert!(app.tabs[app.active_tab]
        .scene
        .dimension_is_annotational(dimension));

    // And back, so the conversion works both ways.
    request(
        &mut app,
        json!({"op":"select","handles":[format!("{:X}", dimension.value())]}),
    );
    request(&mut app, json!({"op":"run","cmd":"DCFORM"}));
    let converted = request(
        &mut app,
        json!({"op":"input","kind":"token","text":"Dynamic"}),
    );
    assert_eq!(converted["ok"], true, "{converted}");
    assert!(
        !app.tabs[app.active_tab]
            .scene
            .dimension_is_annotational(dimension),
        "the selected constraint is dynamic again: {converted}"
    );

    // A selection that carries no dimensional constraint is refused.
    request(&mut app, json!({"op":"select","handles":[&lines[1]]}));
    let started = request(&mut app, json!({"op":"run","cmd":"DCFORM"}));
    assert_eq!(started["status"], "waiting_input", "{started}");
    let refused = request(
        &mut app,
        json!({"op":"input","kind":"token","text":"Annotational"}),
    );
    assert_eq!(
        refused["ok"], false,
        "DCFORM must refuse a selection with no dimensional constraint: {refused}"
    );
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
}

/// A value other than the measured one is not just recorded: the same
/// command that creates the constraint moves the geometry it drives.
#[test]
fn a_typed_constraint_value_moves_the_geometry_it_drives() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricRef, ParametricScope,
    };

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 40,0"}));
    let lines = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .clone();
    let line = document::Handle::new(
        u64::from_str_radix(lines[0]["handle"].as_str().unwrap(), 16).unwrap(),
    );
    let task = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::AddDimensionalConstraint {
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

    let document = &app.tabs[app.active_tab].scene.session.document;
    let document::EntityType::Line(line_entity) = document.get_entity(line).unwrap() else {
        panic!("the picked entity is the line");
    };
    assert!(
        app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .is_some_and(|set| !set.dimensions.is_empty()),
        "the constraint and its dimension were created"
    );
    assert!(
        line_entity.start.x.abs() < 1e-6,
        "the first point stays anchored: {}",
        line_entity.start.x
    );
    assert!(
        (line_entity.end.x - 100.0).abs() < 1e-6,
        "the typed 100 replaces the measured 40 across X: {}",
        line_entity.end.x
    );
    let dimension = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .and_then(|set| set.dimensions.values().next().copied())
        .expect("the constraint drives a dimension");
    let document::EntityType::Dimension(printed) = app.tabs[app.active_tab]
        .scene
        .session.document
        .get_entity(dimension)
        .unwrap()
    else {
        panic!("the constraint's dimension is a dimension");
    };
    assert_eq!(
        printed.base().user_text.as_deref(),
        Some("d1=100"),
        "the label carries the typed value, not the span that was drawn"
    );
}

/// A dynamic dimension is placed automatically: its label point is the
/// zero sentinel and the dimension line's definition point holds where it
/// was drawn. Both survive a save, so the label re-places the same way.
#[test]
fn a_dynamic_dimensions_placement_survives_a_save() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricRef, ParametricScope,
    };

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 700,200 700,240"}));
    let drawn = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .clone();
    let line = document::Handle::new(
        u64::from_str_radix(drawn[0]["handle"].as_str().unwrap(), 16).unwrap(),
    );
    let task = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::AddDimensionalConstraint {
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

    let dimension = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .and_then(|set| set.dimensions.values().next().copied())
        .expect("the constraint drives a dimension");
    let placement = |document: &document::Document| {
        let document::EntityType::Dimension(printed) = document
            .get_entity(dimension)
            .expect("the dimension is in the document")
        else {
            panic!("the constraint's dimension is a dimension");
        };
        (
            printed.base().definition_point,
            printed.base().text_middle_point,
            printed.base().text_user_positioned,
        )
    };
    let (definition, text, positioned) = placement(&app.tabs[app.active_tab].scene.session.document);
    assert!(
        (definition.x - 740.0).abs() < 1e-6,
        "the dimension line keeps the side the label was given on: {definition:?}"
    );
    assert!(
        text == document::types::Vector3::ZERO && !positioned,
        "a dynamic label is placed automatically, not pinned: {text:?}"
    );
    let bytes = document::DxfWriter::new(&app.tabs[app.active_tab].scene.session.document)
        .write_to_vec()
        .unwrap();
    let reopened = document::DxfReader::from_reader(std::io::Cursor::new(bytes))
        .unwrap()
        .read()
        .unwrap();
    let (saved_definition, saved_text, saved_positioned) = placement(&reopened);
    assert!(
        (saved_definition - definition).length() < 1e-6,
        "the dimension line holds its place through the save: {definition:?} -> {saved_definition:?}"
    );
    assert!(
        saved_text == text && saved_positioned == positioned,
        "the label is still auto-placed after the save"
    );
}

/// Editing the value afterwards drives the same geometry: the participant
/// the constraint holds moves to the new value in the edit's own command.
#[test]
fn editing_a_constraint_value_moves_the_geometry_it_drives() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef};

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 40,0"}));
    let drawn = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .clone();
    let line = document::Handle::new(
        u64::from_str_radix(drawn[0]["handle"].as_str().unwrap(), 16).unwrap(),
    );
    let task = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "40".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let end_x = |app: &OpenCADStudio| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(line_entity) = document.get_entity(line).unwrap() else {
            panic!("the picked entity is the line");
        };
        line_entity.end.x
    };
    assert!(
        (end_x(&app) - 40.0).abs() < 1e-6,
        "the measured value leaves the line where it was drawn: {}",
        end_x(&app)
    );

    let edit = request(&mut app, json!({"op":"run","cmd":"DCVALUE d1 100"}));
    assert_eq!(edit["ok"], json!(true), "the value edit ran: {edit}");
    assert!(
        (end_x(&app) - 100.0).abs() < 1e-6,
        "DCVALUE to 100 moved the constrained line: {}",
        end_x(&app)
    );
}

/// Every type the umbrella offers resolves as a command of its own, so
/// the option list is not the only way to reach any of them.
#[test]
fn every_umbrella_type_answers_to_its_own_command_name() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
    let umbrella = request(&mut app, json!({"op":"run","cmd":"GEOMCONSTRAINT"}));
    let prompt = umbrella["state"]["command"]["prompt"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let types: Vec<String> = prompt
        .match_indices('[')
        .next()
        .map(|(start, _)| {
            prompt[start + 1..]
                .split(']')
                .next()
                .unwrap_or("")
                .split('/')
                .map(|token| token.trim().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert!(types.len() >= 12, "the umbrella lists its types: {prompt}");
    request(&mut app, json!({"op":"cancel"}));
    for token in &types {
        let name = format!("GC{}", token.to_uppercase());
        let opened = request(&mut app, json!({"op":"run","cmd": &name}));
        assert!(
            opened["ok"] == json!(true),
            "{name} does not reach the constraint it is named for: {opened}"
        );
        assert!(
            !app.command_line
                .history_plain_text()
                .contains(&format!("Unknown command: {name}")),
            "{name} is not a command"
        );
        request(&mut app, json!({"op":"cancel"}));
    }
}

/// The geometric umbrella's default follows the type used last, the way
/// the dimensional umbrella's does, instead of a fixed `Coincident`.
#[test]
fn geom_constraint_remembers_the_last_type_used() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
    let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect();
    request(&mut app, json!({"op":"select","handles":[&lines[0]]}));
    let applied = request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
    assert_eq!(applied["ok"], true, "{applied}");

    request(&mut app, json!({"op":"select","handles":[&lines[1]]}));
    let umbrella = request(&mut app, json!({"op":"run","cmd":"GEOMCONSTRAINT"}));
    assert_eq!(umbrella["status"], "waiting_input", "{umbrella}");
    let prompt = umbrella["state"]["command"]["prompt"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(
        prompt.contains("<Horizontal>"),
        "the umbrella remembers the type used last: {umbrella}"
    );

    // Enter takes that remembered type, not a fixed Coincident.
    let accepted = request(&mut app, json!({"op":"input","kind":"enter"}));
    assert_eq!(accepted["ok"], true, "{accepted}");
    let horizontal = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .map(|set| {
            set.constraints
                .iter()
                .filter(|constraint| constraint.kind == ConstraintKind::Horizontal)
                .count()
        })
        .unwrap_or(0);
    assert_eq!(
        horizontal, 2,
        "Enter applied the remembered type: {accepted}"
    );
}

/// The dedicated geometric-constraint names run the same handlers as the
/// umbrella's tokens, so the two surfaces cannot drift.
#[test]
fn gc_named_constraints_run_the_umbrella_handlers() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 16,9"}));
    let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect();

    request(
        &mut app,
        json!({"op":"select","handles":[&lines[0], &lines[1]]}),
    );
    let parallel = request(&mut app, json!({"op":"run","cmd":"GCPARALLEL"}));
    assert_eq!(parallel["ok"], true, "{parallel}");
    let parallel_count = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .map(|set| {
            set.constraints
                .iter()
                .filter(|constraint| constraint.kind == ConstraintKind::Parallel)
                .count()
        })
        .unwrap_or(0);
    assert_eq!(
        parallel_count, 1,
        "GCPARALLEL must add the parallel relation: {parallel}"
    );

    // A fresh drawing keeps the second pair clear of the first relation.
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 16,9"}));
    let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect();
    request(
        &mut app,
        json!({"op":"select","handles":[&lines[0], &lines[1]]}),
    );
    let collinear = request(&mut app, json!({"op":"run","cmd":"GCCOLLINEAR"}));
    assert_eq!(collinear["ok"], true, "{collinear}");
    let collinear_count = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .map(|set| {
            set.constraints
                .iter()
                .filter(|constraint| constraint.kind == ConstraintKind::Colinear)
                .count()
        })
        .unwrap_or(0);
    assert_eq!(
        collinear_count, 1,
        "GCCOLLINEAR must add the collinear relation: {collinear}"
    );

    // With nothing selected the pick-driven names wait for their objects.
    request(&mut app, json!({"op":"select","handles":[]}));
    for cmd in ["GCTANGENT", "GCSYMMETRIC"] {
        let waiting = request(&mut app, json!({"op":"run","cmd":cmd}));
        assert_eq!(waiting["status"], "waiting_input", "{cmd}: {waiting}");
        request(&mut app, json!({"op":"cancel"}));
    }
}
