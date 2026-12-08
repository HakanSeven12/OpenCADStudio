//! More prompt commands read the values in their arguments with the
//! typed-entry reader, each with its kind.

use crate::app::{Message, OpenCADStudio};
use document::objects::ObjectType;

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

/// STYLE reads a width factor as a factor and an obliquing angle in any
/// angle unit.
#[test]
fn style_reads_a_width_factor_and_an_obliquing_angle() {
    let mut app = millimetre_drawing();
    let _ = app.run_command_line("STYLE WIDTH Standard =3/2");
    let _ = app.run_command_line("STYLE OBLIQUE Standard 50g");
    // A length is no factor: the width stays.
    let _ = app.run_command_line("STYLE WIDTH Standard 2m");
    let i = app.active_tab;
    let style = app.tabs[i]
        .scene
        .session
        .document
        .text_styles
        .get("Standard")
        .expect("the Standard style")
        .clone();
    assert_eq!(style.width_factor, 1.5);
    assert!((style.oblique_angle - 45f64.to_radians()).abs() < 1e-9);
}

/// MLEADERSTYLE SET reads its lengths as lengths and its scale as a factor.
#[test]
fn mleaderstyle_set_reads_lengths_and_a_scale() {
    let mut app = millimetre_drawing();
    let _ = app.run_command_line("MLEADERSTYLE SET Standard text_height 1cm");
    let _ = app.run_command_line("MLEADERSTYLE SET Standard scale =3/2");
    // A length is no scale: the scale stays.
    let _ = app.run_command_line("MLEADERSTYLE SET Standard scale 2m");
    let i = app.active_tab;
    let style = app.tabs[i]
        .scene
        .session
        .document
        .objects
        .values()
        .find_map(|object| match object {
            ObjectType::MultiLeaderStyle(style) if style.name == "Standard" => Some(style.clone()),
            _ => None,
        })
        .expect("the Standard multileader style");
    assert_eq!(style.text_height, 10.0);
    assert_eq!(style.scale_factor, 1.5);
}

/// BASE reads the base point's coordinates as lengths.
#[test]
fn base_reads_its_point_as_lengths() {
    let mut app = millimetre_drawing();
    let _ = app.dispatch_command("BASE 1cm 2cm");
    let i = app.active_tab;
    let base = app.current_insertion_base(i);
    assert!(
        (base.x - 10.0).abs() < 1e-9 && (base.y - 20.0).abs() < 1e-9,
        "{base:?}"
    );
}
