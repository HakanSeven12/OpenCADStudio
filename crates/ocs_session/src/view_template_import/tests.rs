use super::*;
use crate::view_templates::{new_id, store, Rule, Settings};
use document::objects::Scale;
use document::tables::linetype::{LineTypeComplexContent, LineTypeComplexData, LineTypeElement};

fn rule(linetype: Handle) -> Rule {
    Rule {
        pattern: "A-*".into(),
        settings: Settings {
            frozen: None,
            color: None,
            linetype: Some(linetype),
            lineweight: None,
            transparency: None,
        },
    }
}

fn add_shapes(doc: &mut Document, font: &str) -> Handle {
    let mut style = TextStyle::new("");
    style.handle = doc.allocate_handle();
    style.is_shape_file = true;
    style.font_file = font.into();
    let handle = style.handle;
    doc.text_styles.add_allow_duplicate(style);
    handle
}

fn add_linetype(doc: &mut Document, name: &str, style: Option<Handle>) -> Handle {
    let mut linetype = LineType::new(name);
    linetype.handle = doc.allocate_handle();
    linetype.add_element(LineTypeElement {
        length: -0.1,
        complex: style.map(|style_handle| LineTypeComplexData {
            content: LineTypeComplexContent::Shape { shape_number: 135 },
            style_handle,
            ..Default::default()
        }),
    });
    let handle = linetype.handle;
    doc.line_types.add(linetype).unwrap();
    handle
}

fn add_scale(doc: &mut Document, name: &str, drawing: f64) {
    let handle = doc.allocate_handle();
    let mut scale = Scale::new(name, 1.0, drawing);
    scale.handle = handle;
    doc.objects.insert(handle, ObjectType::Scale(scale));
}

/// A drawing in metres whose template "Plan" has a rule for each of
/// `linetypes`.
fn source(linetypes: &[Handle], mut doc: Document) -> Document {
    doc.header.insertion_units = 6;
    let template = ViewTemplate {
        id: new_id(),
        name: "Plan".into(),
        scale: Some("site".into()),
        rules: linetypes.iter().map(|handle| rule(*handle)).collect(),
    };
    store(&mut doc, &[template]);
    doc
}

#[test]
fn it_holds_what_the_templates_name_and_no_more() {
    let mut doc = Document::new();
    add_linetype(&mut doc, "OTHER", None);
    let fence = add_linetype(&mut doc, "plan|FENCE", None);
    // A temporary scale is no scale of the drawing's list.
    add_scale(&mut doc, "Site", 9.0);
    for object in doc.objects.values_mut() {
        if let ObjectType::Scale(scale) = object {
            scale.is_temporary = true;
        }
    }
    add_scale(&mut doc, "Site", 0.25);
    add_scale(&mut doc, "Detail", 0.005);
    let own = doc.line_types.get_mut("plan|FENCE").unwrap();
    own.xref_dependent = true;
    own.xref_block_record_handle = Handle::new(0xFFFE);
    let gone = Handle::new(0xFFFF);
    let import = Import::read(&source(&[fence, gone], doc));
    assert_eq!(import.templates.len(), 1);
    assert_eq!(import.linetypes.len(), 1);
    assert_eq!(import.linetype_name(fence), Some("FENCE"), "not the xref's");
    assert!(!import.linetypes[0].xref_dependent);
    assert!(import.linetypes[0].xref_block_record_handle.is_null());
    assert_eq!(import.linetype_name(gone), None);
    assert_eq!(import.scales.len(), 1);
    let scale = import.scale("SITE").unwrap();
    assert_eq!((scale.paper, scale.drawing), (1.0, 250.0), "in millimetres");
    assert_eq!(import.scale("Detail"), None);
}

#[test]
fn a_linetype_comes_with_its_shapes_and_only_when_it_lacks() {
    let mut doc = Document::new();
    let style = add_shapes(&mut doc, "fences.shx");
    let fence = add_linetype(&mut doc, "FENCE", Some(style));
    let import = Import::read(&source(&[fence], doc));

    let mut target = Document::new();
    // So that the handles of the two drawings differ.
    add_shapes(&mut target, "other.shx");
    add_linetype(&mut target, "OTHER", None);
    let made = import.bring_linetype(&mut target, "fence").unwrap();
    let own = target.line_types.get("FENCE").unwrap();
    assert_eq!(own.handle, made);
    let points = own.elements[0].complex.as_ref().unwrap().style_handle;
    let shapes = target
        .text_styles
        .iter()
        .find(|style| style.handle == points)
        .unwrap();
    assert_eq!(shapes.font_file, "fences.shx");

    let count = target.line_types.iter().count();
    assert_eq!(import.bring_linetype(&mut target, "FENCE"), Some(made));
    let other = target.line_types.get("OTHER").unwrap().handle;
    assert_eq!(import.bring_linetype(&mut target, "other"), Some(other));
    assert_eq!(target.line_types.iter().count(), count);
    assert_eq!(import.bring_linetype(&mut target, "missing"), None);
}
