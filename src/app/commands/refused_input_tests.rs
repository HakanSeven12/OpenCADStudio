//! A command line that cannot be carried out answers with an error, so a
//! script or a program that sent it learns that nothing was done.

use crate::app::OpenCADStudio;

fn drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn run(app: &mut OpenCADStudio, line: &str) -> bool {
    let request = serde_json::json!({"op": "run", "cmd": line});
    let reply = app.automation_op(&request.to_string());
    reply["ok"].as_bool().unwrap_or(false)
}

/// The lines of `lines` that are not answered as `expected`.
fn wrong(lines: &[&str], expected: bool) -> Vec<String> {
    lines
        .iter()
        .filter(|line| run(&mut drawing(), line) != expected)
        .map(|line| line.to_string())
        .collect()
}

#[test]
fn a_command_without_a_drawing_is_refused() {
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.tabs[app.active_tab].is_start);
    assert!(!run(&mut app, "LINE 0,0 5,5"));
}

#[test]
fn an_unknown_option_is_refused() {
    let refused = wrong(&["VSCURRENT NOPE", "SCALELISTEDIT DELETE 1:77"], false);
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn a_zoom_without_a_usable_value_is_refused() {
    let refused = wrong(
        &["ZOOM SCALE abc", "ZOOM SCALE 0", "ZOOM SCALE -3", "ZOOM CENTER 0,0 0"],
        false,
    );
    assert!(refused.is_empty(), "{refused:#?}");
    let taken = wrong(&["ZOOM SCALE 2", "ZOOM CENTER 0,0 10"], true);
    assert!(taken.is_empty(), "{taken:#?}");
}

#[test]
fn a_variable_refuses_a_value_it_cannot_hold() {
    let refused = wrong(
        &[
            "SETVAR LUNITS 9",
            "SETVAR AUNITS 7",
            "SETVAR INSUNITS -1",
            "SETVAR PDMODE 5",
            "SETVAR PDMODE -1",
            "SETVAR SPLINESEGS 0",
            "SETVAR SPLINETYPE 3",
            "SETVAR OSMODE -1",
            "SETVAR DIMTXT 0",
            "SETVAR DIMASZ -1",
            "SETVAR DIMSCALE -1",
            "SETVAR DIMLFAC 0",
        ],
        false,
    );
    assert!(refused.is_empty(), "{refused:#?}");
    let taken = wrong(
        &[
            "SETVAR LUNITS 5",
            "SETVAR INSUNITS 6",
            "SETVAR PDMODE 35",
            "SETVAR PDMODE 98",
            "SETVAR SPLINESEGS -8",
            "SETVAR SPLINETYPE 5",
            "SETVAR OSMODE 0",
            "SETVAR DIMSCALE 0",
            "SETVAR DIMASZ 0",
            "SETVAR DIMGAP -1",
            "SETVAR DIMLFAC -2",
        ],
        true,
    );
    assert!(taken.is_empty(), "{taken:#?}");
}

#[test]
fn a_name_that_a_drawing_cannot_hold_is_refused() {
    let refused = wrong(
        &[
            "VIEW SAVE a*b",
            "UCS SAVE a*b",
            "TABLESTYLE NEW a*b",
            "MLSTYLE NEW a*b",
            "MLEADERSTYLE NEW a*b",
            "LAYOUT NEW a*b",
        ],
        false,
    );
    assert!(refused.is_empty(), "{refused:#?}");
    let taken = wrong(
        &["UCS SAVE Roof", "TABLESTYLE NEW Parts", "LAYOUT NEW A3"],
        true,
    );
    assert!(taken.is_empty(), "{taken:#?}");
}

#[test]
fn a_refused_multileader_option_leaves_no_style_and_no_undo_step() {
    use document::objects::ObjectType;
    let mut app = drawing();
    let i = app.active_tab;
    let styles = |app: &OpenCADStudio| {
        app.tabs[i]
            .scene
            .session
            .document
            .objects
            .values()
            .filter(|object| matches!(object, ObjectType::MultiLeaderStyle(_)))
            .count()
    };
    let before = styles(&app);
    assert!(!run(&mut app, "MLEADERSTYLE NEW Notes text_height -2"));
    assert_eq!(styles(&app), before);
    assert!(app.tabs[i].history.undo_stack.is_empty());
    assert!(run(&mut app, "MLEADERSTYLE NEW Notes text_height 2"));
    assert_eq!(styles(&app), before + 1);
    let _ = run(&mut app, "UNDO");
    assert_eq!(styles(&app), before);
}
