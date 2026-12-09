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
