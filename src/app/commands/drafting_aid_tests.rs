//! Drafting aids and variables given their value on one line.

use crate::app::OpenCADStudio;

fn drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn run(app: &mut OpenCADStudio, line: &str) -> bool {
    let request = serde_json::json!({"op": "run", "cmd": line});
    app.automation_op(&request.to_string())["ok"] == true
}

#[test]
fn an_aid_takes_the_state_it_is_given() {
    let mut app = drawing();
    for on in [true, true, false, false] {
        let word = if on { "ON" } else { "off" };
        assert!(run(&mut app, &format!("ORTHO {word}")));
        assert_eq!(app.drafting_settings.ortho_mode, on);
        assert!(run(&mut app, &format!("SNAP {word}")));
        assert_eq!(app.snapper.grid_snap(), on);
        assert!(run(&mut app, &format!("GRID {word}")));
        assert_eq!(app.panels_shown.show_grid, on);
        assert!(run(&mut app, &format!("POLAR {word}")));
        assert_eq!(app.prefs.polar, on);
    }
}

#[test]
fn a_number_is_the_spacing() {
    let mut app = drawing();
    let i = app.active_tab;
    assert!(run(&mut app, "SNAP OFF"));
    assert!(run(&mut app, "SNAP 5"));
    assert!(app.snapper.grid_snap());
    assert!(run(&mut app, "GRID 10,20"));
    let spacing = app.tabs[i].scene.active_view_spacing();
    assert_eq!((spacing.snap, spacing.grid), ([5.0, 5.0], [10.0, 20.0]));
    for line in ["SNAP 0", "SNAP -5", "GRID 1,2,3", "ORTHO 5"] {
        assert!(!run(&mut app, line), "{line}");
    }
    let after = app.tabs[i].scene.active_view_spacing();
    assert_eq!((after.snap, after.grid), (spacing.snap, spacing.grid));
}

#[test]
fn the_rest_of_the_line_is_the_next_command() {
    let mut app = drawing();
    let i = app.active_tab;
    let _ = app.run_command_line("ORTHO ON CIRCLE 0,0 5");
    assert!(app.drafting_settings.ortho_mode);
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), 1);
}

#[test]
fn a_variable_without_a_command_of_its_name_is_typed_like_the_others() {
    let mut app = drawing();
    let i = app.active_tab;
    assert!(run(&mut app, "TEXTSIZE 3"));
    assert!(run(&mut app, "FILLMODE 0"));
    assert!(run(&mut app, "ORTHOMODE 1"));
    assert!(run(&mut app, "CELTYPE Continuous"));
    let header = &app.tabs[i].scene.session.document.header;
    assert_eq!(header.text_height, 3.0);
    assert!(!header.fill_mode);
    assert_eq!(header.current_linetype_name, "Continuous");
    assert!(app.drafting_settings.ortho_mode);
    assert!(!run(&mut app, "CELTYPE Nope"));
}

#[test]
fn fill_sets_fillmode() {
    let mut app = drawing();
    let i = app.active_tab;
    let filled = |app: &OpenCADStudio| app.tabs[i].scene.session.document.header.fill_mode;
    for (line, on) in [("FILL OFF", false), ("FILL ON", true), ("FILL TOGGLE", false)] {
        assert!(run(&mut app, line), "{line}");
        assert_eq!(filled(&app), on, "{line}");
    }
    assert!(run(&mut app, "U"));
    assert!(filled(&app), "undone");
}
