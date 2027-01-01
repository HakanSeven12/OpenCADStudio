use crate::app::OpenCADStudio;

fn fresh() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

#[test]
fn a_typed_alias_lights_the_button_of_the_command_it_starts() {
    let mut app = fresh();
    let _ = app.dispatch_command_or_suggest("O");
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
    assert_eq!(app.ribbon.active_tool(), Some("OFFSET"));
    let _ = app.dispatch_command_or_suggest("L");
    assert_eq!(app.ribbon.active_tool(), Some("LINE"));
}

#[test]
fn a_transparent_command_keeps_the_running_command_lit() {
    let mut app = fresh();
    let _ = app.dispatch_command_or_suggest("LINE");
    let _ = app.dispatch_command_or_suggest("'ZOOM E");
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
    assert_eq!(app.ribbon.active_tool(), Some("LINE"));
}

#[test]
fn a_one_shot_command_leaves_nothing_lit() {
    // REGEN cancels the running LINE and finishes at once, so neither
    // its own button nor LINE's may stay lit.
    let mut app = fresh();
    let _ = app.dispatch_command_or_suggest("LINE");
    let _ = app.dispatch_command_or_suggest("REGEN");
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    assert_eq!(app.ribbon.active_tool(), None);
}
