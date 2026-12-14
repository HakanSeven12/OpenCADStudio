//! Linetypes from the program's library take the drawing's sizes: inches in
//! a drawing with MEASUREMENT 0 (imperial), millimetres in a new drawing.
use super::*;

fn new_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn dashes(app: &OpenCADStudio, name: &str) -> Vec<f64> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let lt = doc
        .line_types
        .get(name)
        .expect("the linetype is in the drawing");
    lt.elements.iter().map(|e| e.length).collect()
}

#[test]
fn a_new_drawing_has_the_metric_linetypes() {
    let app = new_drawing();
    assert_eq!(dashes(&app, "DASHED"), vec![12.7, -6.35]);
}

#[test]
fn linetype_load_in_an_imperial_drawing_takes_inches() {
    let mut app = new_drawing();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.measurement = 0;
    doc.line_types.remove("DASHED");
    let _ = app.run_command_line("-LINETYPE LOAD DASHED");
    let lengths = dashes(&app, "DASHED");
    assert!(
        (lengths[0] - 0.5).abs() < 1e-9 && (lengths[1] + 0.25).abs() < 1e-9,
        "{lengths:?}"
    );
}
