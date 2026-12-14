//! HATCH in a drawing with MEASUREMENT 0 (imperial) stores the pattern at
//! its size in inches, 1/25.4 of the metric catalog, except the ISO patterns.
use super::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use document::EntityType;

/// A new drawing with this MEASUREMENT and a circle of radius 10 at 0,0.
fn drawing(measurement: i16) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.measurement = measurement;
    for line in ["CIRCLE", "0,0", "10"] {
        type_line(&mut app, line);
    }
    app
}

/// One input typed at the command line and ended with Enter.
fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

/// The pattern name and the spacing of the first stored line of the hatch.
fn hatched(app: &mut OpenCADStudio) -> (String, f64) {
    let _ = app.run_command_line("HATCH 0,0");
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Hatch(hatch) if !hatch.pattern.lines.is_empty() => {
                let line = &hatch.pattern.lines[0];
                let spacing =
                    (-line.offset.x * line.angle.sin() + line.offset.y * line.angle.cos()).abs();
                Some((hatch.pattern.name.clone(), spacing / hatch.pattern_scale))
            }
            _ => None,
        })
        .expect("HATCH made a pattern hatch")
}

/// The spacing of the first line of a catalog pattern, in millimetres.
fn catalog_spacing(name: &str) -> f64 {
    let entry = crate::scene::model::hatch_patterns::find(name).expect("a catalog pattern");
    f64::from(entry.pat_lines[0].dy.abs())
}

#[test]
fn hatch_in_an_imperial_drawing_stores_the_pattern_in_inches() {
    let mut app = drawing(0);
    for line in ["HPNAME", "ANSI31"] {
        type_line(&mut app, line);
    }
    let (name, spacing) = hatched(&mut app);
    let expected = catalog_spacing(&name) / 25.4;
    assert!(
        (spacing - expected).abs() < 1e-6,
        "{name}: {spacing}, not {expected}"
    );
}

#[test]
fn hatch_in_a_metric_drawing_keeps_the_catalog_size() {
    let mut app = drawing(1);
    for line in ["HPNAME", "ANSI31"] {
        type_line(&mut app, line);
    }
    let (name, spacing) = hatched(&mut app);
    let expected = catalog_spacing(&name);
    assert!(
        (spacing - expected).abs() < 1e-6,
        "{name}: {spacing}, not {expected}"
    );
}

#[test]
fn an_iso_pattern_keeps_its_millimetre_size_in_an_imperial_drawing() {
    let mut app = drawing(0);
    for line in ["HPNAME", "ISO02W100"] {
        type_line(&mut app, line);
    }
    let (name, spacing) = hatched(&mut app);
    assert_eq!(name, "ISO02W100");
    assert!(
        (spacing - catalog_spacing("ISO02W100")).abs() < 1e-6,
        "{spacing}"
    );
}
