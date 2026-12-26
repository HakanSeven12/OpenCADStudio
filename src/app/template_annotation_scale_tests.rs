//! A drawing started from a template draws at the template's annotation scale.

use super::*;
use crate::ui::messages::{DocumentFileMsg, TabMsg};
use document::tables::TextStyle;
use document::EntityType;

/// A template at 1:50 with a current annotative text style of 2.5, in a file of its own.
fn template(ext: &str, test: &str) -> std::path::PathBuf {
    let mut document = document::Document::new();
    crate::app::style_ops::ensure_standard_styles(&mut document);
    let mut style = TextStyle::new("NOTES");
    style.handle = document.allocate_handle();
    style.annotative = true;
    style.height = 2.5;
    document.header.current_text_style_name = style.name.clone();
    document.header.current_text_style_handle = style.handle;
    document.text_styles.add(style).unwrap();
    let scale = document::objects::Scale::new("1:50", 1.0, 50.0);
    crate::scene::annotative::ensure_scale_object(&mut document, &scale);
    document.header.current_annotation_scale = "1:50".to_string();
    let format = if ext == "dwt" { "dwg" } else { ext };
    let bytes = crate::io::save_to_bytes(&document, format, document::DxfVersion::AC1032).unwrap();
    let name = format!("ocs_annotation_scale_{test}_{}.{ext}", std::process::id());
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The annotation scale by name, its multiplier, and the height of a new text in the model.
fn scale(app: &mut OpenCADStudio) -> (String, f32, f64) {
    let _ = app.automation_op(r#"{"op":"run","cmd":"TEXT 0,0 0 NOTE"}"#);
    let scene = &app.tabs[app.active_tab].scene;
    let height = scene.session.document.entities().find_map(|e| match e {
        EntityType::Text(text) => Some(text.height),
        _ => None,
    });
    (
        scene.session.document.header.current_annotation_scale.clone(),
        scene.display_settings.annotation_scale.round(),
        height.expect("a text"),
    )
}

#[test]
fn new_draws_at_the_annotation_scale_of_the_template() {
    for ext in ["dwt", "dwg", "dxf"] {
        let path = template(ext, "new");
        let mut app = OpenCADStudio::new_for_test();
        let chosen = DocumentFileMsg::NewFromTemplate(Some(path.clone()));
        let _ = app.update(Message::DocumentFile(chosen));
        let _ = std::fs::remove_file(&path);
        assert_eq!(scale(&mut app), ("1:50".to_string(), 50.0, 125.0), "{ext}");
    }
}

#[test]
fn qnew_draws_at_the_annotation_scale_of_the_default_template() {
    let path = template("dwt", "qnew");
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.qnew_template = path.to_string_lossy().into_owned();
    let _ = app.update(Message::Tab(TabMsg::New));
    let _ = std::fs::remove_file(&path);
    assert_eq!(scale(&mut app), ("1:50".to_string(), 50.0, 125.0));
    // The next drawing without a template is at 1:1 again.
    app.prefs.qnew_template.clear();
    let _ = app.update(Message::Tab(TabMsg::New));
    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(scene.display_settings.annotation_scale, 1.0);
}
