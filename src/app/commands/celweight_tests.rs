//! SETVAR CELWEIGHT: the lineweight new objects get.

use crate::app::OpenCADStudio;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn celweight(app: &OpenCADStudio) -> i16 {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .header
        .current_line_weight
}

#[test]
fn setvar_celweight_takes_standard_lineweights_only() {
    let mut app = new_app();
    for (value, want) in [("25", 25), ("-2", -2), ("211", 211), ("-3", -3), ("0", 0)] {
        let _ = app.run_command_line(&format!("SETVAR CELWEIGHT {value}"));
        assert_eq!(celweight(&app), want, "{value}");
    }
    // Not a lineweight: refused, the value stays.
    for value in ["26", "212", "-4", "abc"] {
        let _ = app.run_command_line(&format!("SETVAR CELWEIGHT {value}"));
        assert_eq!(celweight(&app), 0, "{value}");
    }
    assert!(crate::modules::registry::is_system_variable("CELWEIGHT"));
}
