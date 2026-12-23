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

/// CHPROP refuses a value the property cannot hold and leaves the object as
/// it was; a name is stored as its table spells it.
#[test]
fn chprop_refuses_impossible_values() {
    let mut app = millimetre_drawing();
    let _ = app.automation_op(r#"{"op":"run","cmd":"-LAYER NEW Walls"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let _ = app.automation_op(r#"{"op":"select","type":"Line"}"#);
    let i = app.active_tab;
    let line = |app: &OpenCADStudio| {
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|e| matches!(e, document::EntityType::Line(_)))
            .expect("the line")
            .common()
            .clone()
    };
    let before = line(&app);
    for bad in [
        "LAYER NOPE",
        "LINETYPE NOPE",
        "LTSCALE 0",
        "LTSCALE -2",
        "TRANSPARENCY 200",
        "TRANSPARENCY -5",
        "COLOR 300",
    ] {
        let errors = app.command_line.error_revision;
        let _ = app.dispatch_command(&format!("CHPROP {bad}"));
        assert_ne!(app.command_line.error_revision, errors, "{bad} is refused");
        assert_eq!(line(&app), before, "{bad} changes nothing");
    }
    let _ = app.dispatch_command("CHPROP LAYER \"walls\"");
    let _ = app.dispatch_command("CHPROP LINETYPE bylayer");
    let _ = app.dispatch_command("CHPROP TRANSPARENCY 20");
    let after = line(&app);
    assert_eq!(after.layer, "Walls");
    assert!(after.linetype.eq_ignore_ascii_case("ByLayer"));
    assert_eq!(
        after.transparency,
        document::types::Transparency::from_percent_points(20.0)
    );
}

/// COLOR takes 1-255, ByLayer and ByBlock; any other number is refused, not
/// taken as white.
#[test]
fn color_refuses_a_number_out_of_range() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    let current = |app: &OpenCADStudio| {
        app.tabs[i].scene.session.document.header.current_entity_color
    };
    let _ = app.dispatch_command("COLOR 5");
    assert_eq!(current(&app), document::types::Color::Index(5));
    for bad in ["COLOR 300", "COLOR -3", "COLOR 1.5"] {
        let _ = app.dispatch_command(bad);
        assert_eq!(current(&app), document::types::Color::Index(5), "{bad}");
    }
}
