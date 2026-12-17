//! UNITMODE is a drawing variable: it sets the drawing's header, and the
//! lengths the app writes follow it. (`dispatch_command`, as in
//! `typed_setvar_tests`: a header variable makes no undo step yet.)

use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;

/// A new architectural drawing to 1/4" (LUNITS 4, LUPREC 2).
fn architectural_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.linear_unit_format = 4;
    header.linear_unit_precision = 2;
    app
}

/// A line typed at the command line and ended with Enter.
fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

#[test]
fn unitmode_sets_the_drawing_and_refuses_other_values() {
    let mut app = architectural_drawing();
    let _ = app.dispatch_command("UNITMODE 1");
    let unit_mode = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .header
            .unit_mode
    };
    assert_eq!(unit_mode(&app), 1);
    let _ = app.dispatch_command("UNITMODE 2");
    assert_eq!(unit_mode(&app), 1, "UNITMODE is 0 or 1");
}

#[test]
fn a_prompt_default_follows_unitmode() {
    let mut app = architectural_drawing();
    let spacing = crate::scene::ViewSpacing {
        grid: [17.5; 2],
        ..Default::default()
    };
    app.set_view_spacing(app.active_tab, spacing);
    let _ = app.dispatch_command("UNITMODE 1");
    type_line(&mut app, "GRIDUNIT");
    let prompt = app.command_line.history.last().unwrap().text.clone();
    assert!(prompt.contains("<1'5-1/2\",1'5-1/2\">"), "{prompt}");
}
