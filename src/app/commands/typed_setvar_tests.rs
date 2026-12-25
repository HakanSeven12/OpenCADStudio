//! SETVAR reads a typed value with the variable's kind: lengths take unit
//! names, angles are in degrees unless a unit is named, and every number
//! takes arithmetic.

use crate::app::{Message, OpenCADStudio};

/// A new drawing in millimetres, with this thread's unit context read from it.
fn millimetre_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    app
}

#[test]
fn a_drawing_variable_reads_with_its_kind() {
    let mut app = millimetre_drawing();
    let _ = app.dispatch_command("SETVAR TEXTSIZE 1cm");
    let _ = app.dispatch_command("SETVAR LTSCALE =3/2");
    let _ = app.dispatch_command("SETVAR PDMODE =1+2");
    let _ = app.dispatch_command("SETVAR LUPREC 2.5");
    let header = &app.tabs[app.active_tab].scene.session.document.header;
    assert_eq!(header.text_height, 10.0);
    assert_eq!(header.linetype_scale, 1.5);
    assert_eq!(header.point_display_mode, 3);
    assert_ne!(header.linear_unit_precision, 2);
}

#[test]
fn an_application_variable_takes_arithmetic_and_angles_take_units() {
    let mut app = millimetre_drawing();
    let _ = app.dispatch_command("SETVAR PICKBOX =2*4");
    let _ = app.dispatch_command("SETVAR SNAPANG 100g");
    let _ = app.dispatch_command("SETVAR ANGBASE =90/2");
    let _ = app.dispatch_command("SETVAR HPGAPTOL 1cm");
    assert_eq!(app.prefs.pick_box, 8);
    assert_eq!(app.prefs.hatch_gap_tolerance, 10.0);
    assert!((app.prefs.snap_angle_deg - 90.0).abs() < 1e-4);
    let base = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .header
        .angle_base;
    assert!((base - 45f64.to_radians()).abs() < 1e-12);
}

#[test]
fn text_and_points_pass_through_unchanged() {
    assert_eq!(
        crate::app::sysvars::typed_value("HPLAYER", "Hatch-1"),
        "Hatch-1"
    );
    assert_eq!(
        crate::app::sysvars::typed_value("GRIDUNIT", "10,10"),
        "10,10"
    );
    assert_eq!(crate::app::sysvars::typed_value("PICKBOX", "=2*4"), "8");
    assert_eq!(crate::app::sysvars::typed_value("PICKBOX", "3*3"), "9");
}

/// LWDEFAULT is a program setting and takes the standard lineweights only.
#[test]
fn lwdefault_takes_a_standard_lineweight() {
    let mut app = millimetre_drawing();
    // The setting is shared by the tests of this process, so it only goes
    // back to its usual value here.
    app.prefs.default_lineweight = 0;
    let _ = app.dispatch_command("LWDEFAULT 24");
    assert_eq!(app.prefs.default_lineweight, 0, "24 is no lineweight");
    let _ = app.dispatch_command("LWDEFAULT 25");
    assert_eq!(app.prefs.default_lineweight, 25);
    assert_eq!(app.display_options.default_lineweight, 25);
}

#[test]
fn a_variable_command_reads_with_its_kind() {
    let mut app = millimetre_drawing();
    let _ = app.dispatch_command("LTSCALE =2*3");
    let _ = app.dispatch_command("PDSIZE 1cm");
    let _ = app.dispatch_command("PDMODE =1+2");
    let header = &app.tabs[app.active_tab].scene.session.document.header;
    assert_eq!(header.linetype_scale, 6.0);
    assert_eq!(header.point_display_size, 10.0);
    assert_eq!(header.point_display_mode, 3);
}

/// Types `text` in the QuickCalc palette and presses Enter.
fn quick_calc(app: &mut OpenCADStudio, text: &str) {
    use crate::ui::window::quick_calc::QuickCalcMsg;
    let _ = app.update(Message::QuickCalc(QuickCalcMsg::Input(text.into())));
    let _ = app.update(Message::QuickCalc(QuickCalcMsg::Submit));
}

#[test]
fn a_typed_value_reads_quickcalc_variables_ans_and_system_variables() {
    let mut app = millimetre_drawing();
    quick_calc(&mut app, "$w = 4");
    quick_calc(&mut app, "2*3");
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .header
        .linear_unit_precision = 3;
    // An update refreshes what the typed-entry reader looks up.
    let _ = app.update(Message::CommandInput(String::new()));
    let _ = app.dispatch_command("SETVAR PICKBOX =$w*2");
    assert_eq!(app.prefs.pick_box, 8, "a QuickCalc variable");
    let _ = app.dispatch_command("SETVAR PICKBOX =ans+1");
    assert_eq!(app.prefs.pick_box, 7, "QuickCalc's last answer");
    let _ = app.dispatch_command("SETVAR PICKBOX =getvar(luprec)+1");
    assert_eq!(app.prefs.pick_box, 4, "a system variable");
    // A new answer with the drawing unchanged is read too.
    quick_calc(&mut app, "5*2");
    let _ = app.update(Message::CommandInput(String::new()));
    let _ = app.dispatch_command("SETVAR PICKBOX =ans");
    assert_eq!(app.prefs.pick_box, 10, "QuickCalc's newest answer");
}

/// A routine that saves OSMODE, sets it to 0 and puts it back must get the
/// snaps of the status bar, not the ones the drawing was opened with.
#[test]
fn osmode_and_orthomode_answer_what_the_status_bar_shows() {
    use crate::app::plugin_host::HostSession;
    use ocs_plugin_api::host::HostSettingValue::Number;
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    app.snapper.enabled = [crate::snap::SnapType::Midpoint].into_iter().collect();
    app.snapper.snap_enabled = true;
    app.drafting_settings.ortho_mode = true;

    let host = HostSession::new(&mut app, i);
    assert_eq!(host.system_variable("OSMODE"), Some(Number(2.0)));
    assert_eq!(host.system_variable("ORTHOMODE"), Some(Number(1.0)));
    for (name, value) in [("OSMODE", "<2>"), ("ORTHOMODE", "<1>")] {
        let before = app.command_line.history_plain_text().len();
        let _ = app.dispatch_command(&format!("SETVAR {name}"));
        let said = app.command_line.history_plain_text()[before..].to_string();
        assert!(said.contains(value), "{name}: {said}");
    }
}
