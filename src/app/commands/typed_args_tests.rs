//! Prompt commands read the values in their arguments with the typed-entry
//! reader: unit names, mixed units and arithmetic, in the drawing's unit.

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

/// -STYLE's arguments: the height a length, the width a factor, the
/// obliquing angle an angle.
#[test]
fn style_arguments_read_with_their_kinds() {
    let mut app = millimetre_drawing();
    let _ =
        app.dispatch_command(r#"-STYLE ["T1","txt.shx","1cm","=3/2","10d","N","N","N","N","N"]"#);
    let i = app.active_tab;
    let style = app.tabs[i]
        .scene
        .session
        .document
        .text_styles
        .get("T1")
        .expect("the style is made")
        .clone();
    assert_eq!(style.height, 10.0);
    assert_eq!(style.width_factor, 1.5);
    assert!((style.oblique_angle - 10f64.to_radians()).abs() < 1e-12);
}

/// -LAYER's transparency is a factor: arithmetic works.
#[test]
fn layer_transparency_reads_a_factor() {
    let mut app = millimetre_drawing();
    let _ = app.dispatch_command(r#"-LAYER ["TRANSPARENCY","=100/4","0"]"#);
    let i = app.active_tab;
    let layer = app.tabs[i]
        .scene
        .session
        .document
        .layers
        .get("0")
        .expect("layer 0")
        .clone();
    assert_eq!(
        layer.transparency,
        document::types::Transparency::from_percent(0.25)
    );
}
