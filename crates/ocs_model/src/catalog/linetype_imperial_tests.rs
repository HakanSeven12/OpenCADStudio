//! A drawing with MEASUREMENT 0 (imperial) takes the metric bundled
//! linetypes at 1/25.4 the size, except the ISO linetypes and a user's own.

use super::linetypes::{
    ensure_catalog_linetype, populate_document_from_source, reload_document_named, unit_factor,
};
use document::tables::linetype::LineTypeComplexContent;
use document::Document;

fn drawing(measurement: i16) -> Document {
    let mut doc = Document::new();
    doc.header.measurement = measurement;
    doc
}

fn lengths(doc: &Document, name: &str) -> Vec<f64> {
    let lt = doc
        .line_types
        .get(name)
        .expect("the linetype is in the drawing");
    lt.elements.iter().map(|e| e.length).collect()
}

fn close(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
}

#[test]
fn dashed_is_in_inches_in_an_imperial_drawing() {
    let mut imperial = drawing(0);
    assert!(ensure_catalog_linetype(&mut imperial, "DASHED"));
    assert!(close(&lengths(&imperial, "DASHED"), &[0.5, -0.25]));
    let lt = imperial.line_types.get("DASHED").unwrap();
    assert!(
        (lt.pattern_length - 0.75).abs() < 1e-9,
        "{}",
        lt.pattern_length
    );

    let mut metric = drawing(1);
    assert!(ensure_catalog_linetype(&mut metric, "DASHED"));
    assert!(close(&lengths(&metric, "DASHED"), &[12.7, -6.35]));
}

#[test]
fn an_iso_linetype_keeps_its_millimetre_size() {
    let mut imperial = drawing(0);
    let mut metric = drawing(1);
    assert!(ensure_catalog_linetype(&mut imperial, "ISO02W100"));
    assert!(ensure_catalog_linetype(&mut metric, "ISO02W100"));
    assert_eq!(
        lengths(&imperial, "ISO02W100"),
        lengths(&metric, "ISO02W100")
    );
}

#[test]
fn shapes_scale_with_the_dashes() {
    let mut imperial = drawing(0);
    assert!(ensure_catalog_linetype(&mut imperial, "FENCELINE1"));
    assert!(close(
        &lengths(&imperial, "FENCELINE1"),
        &[0.25, -0.1, -0.1, 1.0]
    ));
    let shape = imperial.line_types.get("FENCELINE1").unwrap().elements[1]
        .complex
        .as_ref()
        .expect("the circle rides on the gap");
    assert!(matches!(
        shape.content,
        LineTypeComplexContent::Shape { .. }
    ));
    assert!((shape.scale - 0.1).abs() < 1e-9, "{}", shape.scale);
    assert!((shape.offset[0] + 0.1).abs() < 1e-9, "{:?}", shape.offset);
}

#[test]
fn text_scales_with_the_dashes() {
    let mut imperial = drawing(0);
    assert!(ensure_catalog_linetype(&mut imperial, "GAS_LINE"));
    let text = imperial.line_types.get("GAS_LINE").unwrap().elements[1]
        .complex
        .as_ref()
        .expect("GAS rides on the gap");
    assert!((text.scale - 0.1).abs() < 1e-9, "{}", text.scale);
    assert!((text.offset[0] + 0.1).abs() < 1e-9 && (text.offset[1] + 0.05).abs() < 1e-9);
}

#[test]
fn a_users_own_definition_keeps_its_size() {
    let mut imperial = drawing(0);
    let own = "*DASHED,My dashed\nA,.5,-.25\n*MYLINE,Mine\nA,2,-1\n";
    assert_eq!(populate_document_from_source(&mut imperial, own, None), 2);
    assert!(close(&lengths(&imperial, "DASHED"), &[0.5, -0.25]));
    assert!(close(&lengths(&imperial, "MYLINE"), &[2.0, -1.0]));
}

#[test]
fn a_reload_from_the_library_takes_the_drawing_size() {
    let mut imperial = drawing(0);
    let own = "*DASHED,My dashed\nA,3,-3\n";
    populate_document_from_source(&mut imperial, own, None);
    let source = super::linetypes::catalog_source();
    assert_eq!(
        reload_document_named(&mut imperial, &source, None, &["DASHED".into()]),
        1
    );
    assert!(close(&lengths(&imperial, "DASHED"), &[0.5, -0.25]));
}

#[test]
fn a_metric_drawing_keeps_every_size() {
    let metric = drawing(1);
    let lt = document::tables::LineType::new("DASHED");
    assert_eq!(unit_factor(&metric, &lt), 1.0);
}
