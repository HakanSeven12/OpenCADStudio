//! MEASUREMENT is a drawing variable: SETVAR and the typed name set it, and
//! new hatches and loaded linetypes follow it. (`dispatch_command`, as in `typed_setvar_tests`: a
//! header variable makes no undo step yet.)
use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use document::EntityType;

fn new_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn measurement(app: &OpenCADStudio) -> i16 {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .header
        .measurement
}

/// One input typed at the command line and ended with Enter.
fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

#[test]
fn measurement_sets_the_drawing_and_refuses_other_values() {
    let mut app = new_drawing();
    assert_eq!(measurement(&app), 1, "a new drawing is metric");
    let _ = app.dispatch_command("MEASUREMENT 0");
    assert_eq!(measurement(&app), 0);
    let _ = app.dispatch_command("MEASUREMENT 2");
    assert_eq!(measurement(&app), 0, "MEASUREMENT is 0 or 1");
}

#[test]
fn a_hatch_after_measurement_0_uses_the_inch_pattern() {
    let mut app = new_drawing();
    let _ = app.dispatch_command("MEASUREMENT 0");
    for line in ["CIRCLE", "0,0", "10", "HPNAME", "ANSI31"] {
        type_line(&mut app, line);
    }
    let _ = app.run_command_line("HATCH 0,0");
    let i = app.active_tab;
    let spacing = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Hatch(hatch) if !hatch.pattern.lines.is_empty() => {
                let line = &hatch.pattern.lines[0];
                let spacing =
                    (-line.offset.x * line.angle.sin() + line.offset.y * line.angle.cos()).abs();
                Some(spacing / hatch.pattern_scale)
            }
            _ => None,
        })
        .expect("HATCH made a pattern hatch");
    assert!(
        (spacing - 0.125).abs() < 1e-6,
        "ANSI31 is 1/8\" apart, not {spacing}"
    );
}

#[test]
fn a_linetype_loaded_after_measurement_0_is_in_inches() {
    let mut app = new_drawing();
    let _ = app.dispatch_command("MEASUREMENT 0");
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .line_types
        .remove("DASHED");
    let _ = app.run_command_line("-LINETYPE LOAD DASHED");
    let doc = &app.tabs[i].scene.session.document;
    let lengths: Vec<f64> = doc
        .line_types
        .get("DASHED")
        .expect("DASHED loaded")
        .elements
        .iter()
        .map(|e| e.length)
        .collect();
    assert_eq!(lengths, vec![0.5, -0.25]);
}
