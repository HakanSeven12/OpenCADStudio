//! A dimension's own label is an MTEXT, the form other programs give it in the
//! dimension's block: a TEXT of the same letters is centred another way and
//! stands beside it (#6070).

use crate::app::OpenCADStudio;
use document::entities::AttachmentPoint;
use document::EntityType;

/// The block a save gives a dimension holds its label as an MTEXT centred on
/// the dimension's text point, plain or turned.
#[test]
fn the_label_of_a_saved_dimension_is_an_mtext_on_its_text_point() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in ["DIMALIGNED 0,0 100,0 50,20", "DIMALIGNED 0,0 0,150 -20,70", "DIMALIGNED 0,0 60,80 20,60"] {
        let _ = app.run_command_line(line);
    }
    let mut document = app.tabs[app.active_tab].scene.session.document.clone();
    crate::scene::explode::bake_dimension_blocks(&mut document);
    let dimensions: Vec<_> = document
        .entities()
        .filter_map(|e| if let EntityType::Dimension(d) = e { Some(d.base().block_name.clone()) } else { None })
        .collect();
    assert_eq!(dimensions.len(), 3);
    let expected = [("100", [50.0, 21.875]), ("150", [-21.875, 75.0]), ("100", [12.5, 53.125])];
    for (block, (value, at)) in dimensions.into_iter().zip(expected) {
        let record = document.block_records.get(&block).expect("a block");
        let label = record.entity_handles.iter().find_map(|h| match document.get_entity(*h) {
            Some(EntityType::MText(text)) => Some(text),
            Some(EntityType::Text(text)) => panic!("a TEXT: {text:?}"),
            _ => None,
        });
        let label = label.expect("a label");
        assert!(label.value.starts_with(&format!("\\A1;{value}")), "{}", label.value);
        assert_eq!(label.attachment_point, AttachmentPoint::MiddleCenter);
        assert!((label.insertion_point.x - at[0]).hypot(label.insertion_point.y - at[1]) < 1e-9, "{:?}", label.insertion_point);
    }
}

/// A label wider than ten units with a space in it has no width to wrap at
/// (#6175): only a break typed into it ends a line.
#[test]
fn a_wide_label_with_a_space_stays_on_one_line() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in [
        "DIMLUNIT 4", "DIMFRAC 2", "DIMTAD 1", "DIMDEC 3", "DIMSCALE 48", "DIMTXT 0.09375",
        "DIMLINEAR 0,0 0,97.375 40,50",
    ] {
        let _ = app.run_command_line(line);
    }
    let mut document = app.tabs[app.active_tab].scene.session.document.clone();
    crate::scene::explode::bake_dimension_blocks(&mut document);
    let label = document
        .entities()
        .find_map(|e| if let EntityType::MText(text) = e { Some(text.clone()) } else { None })
        .expect("a label");
    assert!(label.value.contains("8'-1 3/8\""), "{}", label.value);
    assert_eq!(label.rectangle_width, 0.0);
}
