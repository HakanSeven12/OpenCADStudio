//! The text editor ribbon's style list.

use crate::app::OpenCADStudio;
use document::{EntityType, MText};
use glam::DVec3;

#[test]
fn the_style_list_leaves_out_the_nameless_shape_file_entry() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    let doc = &mut app.tabs[tab].scene.session.document;
    // A new drawing holds the nameless shape file of the complex linetypes.
    assert!(doc
        .text_styles
        .iter()
        .any(|s| s.is_shape_file && s.name.is_empty()));
    let text = MText::with_value("ab", document::types::Vector3::new(0., 0., 0.));
    let h = doc.add_entity(EntityType::MText(Box::new(text))).unwrap();
    app.open_mtext_editor(DVec3::ZERO, Some(h), "ab", 2.5, None);

    let ribbon = app.text_editor_ribbon_state().unwrap();
    assert!(
        ribbon.styles.iter().all(|name| !name.is_empty()),
        "{:?}",
        ribbon.styles
    );
    assert!(
        ribbon.styles.iter().any(|name| name == "Standard"),
        "{:?}",
        ribbon.styles
    );
    assert_eq!(ribbon.styles.len(), ribbon.style_faces.len());
    assert_eq!(ribbon.styles.len(), ribbon.style_annotative.len());
}
