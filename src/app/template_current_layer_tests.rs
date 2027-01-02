//! A drawing started from a template draws on the template's current layer.

use super::*;
use crate::ui::messages::{DocumentFileMsg, TabMsg};
use document::entities::EntityCommon;
use document::EntityType;

/// A template with the layers `0` and `WALLS`, `WALLS` current, in a file of its own.
fn template(ext: &str, test: &str) -> std::path::PathBuf {
    let name = format!("ocs_current_layer_{test}_{}.{ext}", std::process::id());
    let path = std::env::temp_dir().join(name);
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LAYER NEW WALLS"}"#);
    let i = app.active_tab;
    app.set_current_layer_name(i, "WALLS").unwrap();
    let p = path.to_string_lossy().replace('\\', "\\\\");
    let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
    assert_eq!(saved["ok"], true, "{}", saved["error"]);
    path
}

/// The current layer as the tab, the header and the ribbon have it, then the layer of a new line.
fn layers(app: &mut OpenCADStudio) -> [String; 4] {
    let i = app.active_tab;
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let document = &app.tabs[i].scene.session.document;
    let line: Option<&EntityCommon> = document.entities().find_map(|e| match e {
        EntityType::Line(line) => Some(&line.common),
        _ => None,
    });
    [
        app.tabs[i].active_layer.clone(),
        document.header.current_layer_name.clone(),
        app.ribbon.active_layer.clone(),
        line.expect("a line").layer.clone(),
    ]
}

#[test]
fn new_draws_on_the_current_layer_of_the_template() {
    for ext in ["dwt", "dwg", "dxf"] {
        let path = template(ext, "new");
        let mut app = OpenCADStudio::new_for_test();
        let chosen = DocumentFileMsg::NewFromTemplate(Some(path.clone()));
        let _ = app.update(Message::DocumentFile(chosen));
        let _ = std::fs::remove_file(&path);
        assert_eq!(layers(&mut app), ["WALLS"; 4], "{ext}");
        assert_eq!(app.tabs[app.active_tab].layers.current_layer, "WALLS", "{ext}");
    }
}

#[test]
fn qnew_draws_on_the_current_layer_of_the_default_template() {
    let path = template("dwt", "qnew");
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.qnew_template = path.to_string_lossy().into_owned();
    let _ = app.update(Message::Tab(TabMsg::New));
    assert_eq!(layers(&mut app), ["WALLS"; 4]);
    // The next drawing without a template is on layer 0 again.
    app.prefs.qnew_template.clear();
    let _ = app.update(Message::Tab(TabMsg::New));
    let _ = std::fs::remove_file(&path);
    assert_eq!(layers(&mut app), ["0"; 4]);
}

/// From Template on the Start page lists plain drawings of the template folder
/// too, not only `.dwt` files (#6135).
#[test]
fn the_template_list_has_plain_drawings() {
    let dir = std::env::temp_dir().join(format!("ocs_template_list_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["b.DWG", "a.dwt", "c.dxf", "notes.txt"] {
        std::fs::write(dir.join(name), b"").unwrap();
    }
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.qnew_template = dir.join("a.dwt").to_string_lossy().into_owned();
    let listed = app.template_folder_files();
    let _ = std::fs::remove_dir_all(&dir);
    let names: Vec<_> = listed.iter().filter_map(|path| path.file_name()?.to_str()).collect();
    assert_eq!(names, ["a.dwt", "b.DWG", "c.dxf"]);
}

/// A new drawing opens on the view saved in the default template, not on the
/// drawing limits (#6561).
#[test]
fn qnew_opens_on_the_saved_view_of_the_default_template() {
    let path = std::env::temp_dir().join(format!("ocs_template_view_{}.dwt", std::process::id()));
    let view = |app: &OpenCADStudio| {
        let camera = app.tabs[app.active_tab].scene.view_state.camera.borrow();
        (camera.target, camera.ortho_size())
    };
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LIMITS 0,0 4000,4000"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"ZOOM C 100,50 20"}"#);
    let saved_view = view(&app);
    // The program does this at its next tick.
    let i = app.active_tab;
    app.tabs[i].scene.sync_camera_to_document();
    let p = path.to_string_lossy().replace('\\', "\\\\");
    let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
    assert_eq!(saved["ok"], true, "{}", saved["error"]);
    app.prefs.qnew_template = path.to_string_lossy().into_owned();
    let _ = app.update(Message::Tab(TabMsg::New));
    let _ = std::fs::remove_file(&path);
    let opened = view(&app);
    assert!((opened.0 - saved_view.0).length() < 1e-3, "{opened:?} {saved_view:?}");
    assert!((opened.1 - saved_view.1).abs() < 1e-3 * saved_view.1, "{opened:?} {saved_view:?}");
}

/// With nothing selected, the Properties panel shows what new objects get,
/// whatever changed it (#6563).
#[test]
fn the_properties_panel_follows_the_current_layer_and_color() {
    use crate::scene::model::object::PropValue;
    use crate::ui::message::Message;
    use crate::ui::ribbon::RibbonMsg;
    let shown = |app: &OpenCADStudio, field: &str| {
        let sections = &app.tabs[app.active_tab].properties.sections;
        let rows = sections.iter().flat_map(|section| &section.props);
        rows.into_iter().find(|row| row.field == field).expect("a row").value.clone()
    };
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LAYER NEW WALLS"}"#);
    app.refresh_properties();
    assert_eq!(shown(&app, "layer"), PropValue::LayerChoice("0".into()));

    let _ = app.update(Message::Ribbon(RibbonMsg::LayerChanged("WALLS".into())));
    assert_eq!(shown(&app, "layer"), PropValue::LayerChoice("WALLS".into()));

    let red = document::types::Color::from_index(1);
    let _ = app.update(Message::Ribbon(RibbonMsg::ColorChanged(red)));
    assert_eq!(shown(&app, "color"), PropValue::ColorChoice(red));
}
