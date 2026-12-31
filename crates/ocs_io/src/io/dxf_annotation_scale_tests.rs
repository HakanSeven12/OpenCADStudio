use crate::io::test_support::*;
use super::*;
use document::objects::Scale;

#[test]
fn a_dxf_opens_at_its_saved_annotation_scale() {
    let doc = reopened_at("1:100", Some(Scale::new("1:100", 1.0, 100.0)));
    assert_eq!(doc.header.current_annotation_scale, "1:100");
    assert!((doc.header.annotation_scale_value - 0.01).abs() < 1e-12);
    assert_eq!(doc.drawing_variable("CANNOSCALE"), Some("1:100"));
}

#[test]
fn a_dxf_keeps_its_annotation_scale_through_another_save() {
    let doc = reopened_at("1:100", Some(Scale::new("1:100", 1.0, 100.0)));
    let bytes = save_to_bytes(&doc, "dxf", document::DxfVersion::AC1027).expect("save");
    let again = load_bytes("drawing.dxf", bytes).expect("open");
    assert_eq!(again.header.current_annotation_scale, "1:100");
    assert_eq!(again.drawing_variable("CANNOSCALE"), Some("1:100"));
}

#[test]
fn a_dxf_annotation_scale_takes_the_spelling_of_its_record() {
    let doc = reopened_at("detail", Some(Scale::new("DETAIL", 1.0, 20.0)));
    assert_eq!(doc.header.current_annotation_scale, "DETAIL");
}

#[test]
fn a_dxf_annotation_scale_missing_from_the_list_stays_at_the_default() {
    let default = Document::new();
    let doc = reopened_at("no such scale", None);
    assert_eq!(
        doc.header.current_annotation_scale,
        default.header.current_annotation_scale
    );
    assert_eq!(
        doc.header.annotation_scale_value,
        default.header.annotation_scale_value
    );
}
