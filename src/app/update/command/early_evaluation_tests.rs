use crate::app::{Message, OpenCADStudio};
use crate::entities::entry::early_evaluation;
use crate::ui::command_line::CommandLineMsg;

/// A drawing whose unit is `insunits` (6 metres, 4 millimetres).
fn drawing(insunits: i16) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = insunits;
    app
}

fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

/// Text only the typed-entry reader reads passes the command line's early
/// step unchanged; plain arithmetic and keywords still go through it.
#[test]
fn the_early_step_passes_unit_text_through() {
    for text in [
        "100+2m",
        "2m + 45cm",
        "1 1/2in",
        "9 1/2",
        "45d30'",
        "sin(30deg)",
        "2+2m,3",
    ] {
        assert_eq!(early_evaluation(text), text, "{text:?}");
    }
    // The early step's own results, as before.
    for (text, evaluated) in [
        ("12/2", "6"),
        ("10-5,0", "5,0"),
        ("@10-5,0", "@5,0"),
        ("M", "M"),
        ("50", "50"),
    ] {
        assert_eq!(early_evaluation(text), evaluated, "{text:?}");
    }
}

/// Feet and inches typed whole still become a number in the early step, so
/// a reader that takes only a bare number gets the value in drawing units.
#[test]
fn the_early_step_still_reads_whole_feet_and_inches() {
    let mut app = drawing(6);
    // An update seeds this thread's unit context from the drawing (metres).
    let _ = app.update(Message::CommandInput(String::new()));
    for (text, metres) in [("5'", 1.524), ("5'6\"", 1.6764), ("=5'", 1.524)] {
        let evaluated = early_evaluation(text);
        let value: f64 = evaluated
            .parse()
            .unwrap_or_else(|_| panic!("{text:?} gave {evaluated:?}"));
        assert!((value - metres).abs() < 1e-9, "{text:?} gave {value}");
        let row = app.property_expression_value(text);
        let value: f64 = row
            .parse()
            .unwrap_or_else(|_| panic!("Properties {text:?} gave {row:?}"));
        assert!(
            (value - metres).abs() < 1e-9,
            "Properties {text:?} gave {value}"
        );
    }
    let row = app.property_expression_value("9 1/2\"");
    let value: f64 = row.parse().unwrap_or_else(|_| panic!("gave {row:?}"));
    assert!(
        (value - 9.5 * 0.0254).abs() < 1e-9,
        "Properties 9 1/2\" gave {value}"
    );
}

/// CIRCLE's radius prompt reads only a bare number: `5'6"` reaches it as
/// the number of drawing units the early step made of it.
#[test]
fn a_bare_number_prompt_takes_feet_and_inches() {
    let mut app = drawing(6);
    type_line(&mut app, "CIRCLE");
    type_line(&mut app, "0,0");
    type_line(&mut app, "5'6\"");
    let i = app.active_tab;
    let document = &app.tabs[i].scene.session.document;
    let entity = document.entities().last().expect("no circle from 5'6\"");
    let bb = entity.as_entity().bounding_box();
    let radius = (bb.max.x - bb.min.x) / 2.0;
    assert!((radius - 1.6764).abs() < 1e-6, "radius {radius}");
}

/// The Properties rows' early step passes unit text through too, once the
/// calculator has not read it.
#[test]
fn the_properties_early_step_passes_unit_text_through() {
    let app = drawing(6);
    for text in ["1 1/2in", "9 1/2", "45d30'", "2+2m,3"] {
        assert_eq!(app.property_expression_value(text), text, "{text:?}");
    }
    for (text, evaluated) in [
        ("12/2", "6"),
        ("10-5,0", "5,0"),
        ("@10-5,0", "@5,0"),
        ("M", "M"),
        ("50", "50"),
    ] {
        assert_eq!(app.property_expression_value(text), evaluated, "{text:?}");
    }
    // A Properties row reads what passes through with the drawing's unit.
    assert_eq!(
        crate::entities::common::parse_f64(&app.property_expression_value("9 1/2")),
        Some(9.5)
    );
}

/// The size of the rectangle RECTANG draws from typed dimensions.
fn rectangle_size(insunits: i16, length: &str, width: &str) -> (f64, f64) {
    let mut app = drawing(insunits);
    type_line(&mut app, "RECTANG");
    type_line(&mut app, "0,0");
    type_line(&mut app, "D");
    type_line(&mut app, length);
    type_line(&mut app, width);
    type_line(&mut app, "1,1");
    let i = app.active_tab;
    let document = &app.tabs[i].scene.session.document;
    let entity = document
        .entities()
        .last()
        .unwrap_or_else(|| panic!("no rectangle from {length:?} by {width:?}"));
    let bb = entity.as_entity().bounding_box();
    (bb.max.x - bb.min.x, bb.max.y - bb.min.y)
}

/// A distance prompt reads unit text with the drawing's unit: a plain number
/// counts drawing units, a unit name converts.
#[test]
fn a_distance_prompt_reads_unit_text_in_the_drawing_unit() {
    let close = |got: (f64, f64), expected: (f64, f64)| {
        assert!(
            (got.0 - expected.0).abs() < 1e-6 && (got.1 - expected.1).abs() < 1e-6,
            "got {got:?}, expected {expected:?}"
        );
    };
    // Metres: 100 metres and 2 metres; 2 metres and 45 centimetres.
    close(rectangle_size(6, "100+2m", "2m+45cm"), (102.0, 2.45));
    // Millimetres: the early step once made `100+2m` into `102m`, 102000.
    close(rectangle_size(4, "100+2m", "2m+45cm"), (2100.0, 2450.0));
}

/// TEXT's height prompt reads only a bare number and reports an error on
/// anything else: `5'6"` must reach it as a number.
#[test]
fn a_bare_number_height_takes_feet_and_inches() {
    let mut app = drawing(6);
    type_line(&mut app, "TEXT");
    type_line(&mut app, "0,0");
    type_line(&mut app, "5'6\"");
    assert!(
        app.command_line.last_error.is_none(),
        "{:?}",
        app.command_line.last_error
    );
    let prompt = app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .map(|c| c.prompt())
        .unwrap_or_default();
    assert!(prompt.to_uppercase().contains("ROTATION"), "{prompt}");
}
