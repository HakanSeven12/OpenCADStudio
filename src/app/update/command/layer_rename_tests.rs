use super::*;

use crate::app::OpenCADStudio;
use document::entities::Line;
use document::{EntityType, Handle};

fn app_with_editing_layer() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.on_layer_new();
    app
}

fn rename_layer(app: &mut OpenCADStudio, old_name: &str, new_name: &str) {
    let i = app.active_tab;
    assert!(
        app.tabs[i]
            .layers
            .layers
            .iter()
            .any(|layer| layer.name == old_name),
        "layer exists in panel"
    );
    app.tabs[i].layers.editing = Some(old_name.to_string());
    app.tabs[i].layers.edit_buf = new_name.to_string();
    let _ = app.on_layer_rename_commit();
}

#[test]
fn new_layer_stays_below_current_until_its_name_is_committed() {
    use document::tables::Layer;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for name in ["ALPHA", "ZULU", "Layer1"] {
        let mut layer = Layer::new(name);
        layer.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.layers.add(layer).unwrap();
    }
    app.set_current_layer_name(i, "ZULU").unwrap();
    app.tabs[i].layers.filter = "ALPHA".into();

    let _ = app.on_layer_new();
    let panel = &app.tabs[i].layers;
    let names: Vec<_> = panel.layers.iter().map(|layer| layer.name.as_str()).collect();
    let zulu = names.iter().position(|name| *name == "ZULU").unwrap();
    assert_eq!(names[zulu + 1], "Layer2");
    let shown: Vec<_> = panel.visible_indices().iter()
        .map(|&idx| panel.layers[idx].name.as_str())
        .collect();
    assert_eq!(shown, ["ALPHA", "ZULU", "Layer2"]);

    app.tabs[i].layers.refresh_sort();
    let names: Vec<_> = app.tabs[i].layers.layers.iter().map(|layer| layer.name.as_str()).collect();
    let zulu = names.iter().position(|name| *name == "ZULU").unwrap();
    assert_eq!(names[zulu + 1], "Layer2");

    app.tabs[i].layers.edit_buf = "BETA".into();
    let _ = app.on_layer_rename_commit();
    let panel = &app.tabs[i].layers;
    assert!(panel.pending_new_layer.is_none());
    let names: Vec<_> = panel.layers.iter().map(|layer| layer.name.as_str()).collect();
    assert!(names.iter().position(|name| *name == "BETA").unwrap() <
        names.iter().position(|name| *name == "ZULU").unwrap());
    let shown: Vec<_> = panel.visible_indices().iter()
        .map(|&idx| panel.layers[idx].name.as_str())
        .collect();
    assert_eq!(shown, ["ALPHA"]);

    app.tabs[i].layers.sort_col = None;
    let _ = app.on_layer_new();
    assert!(app.tabs[i].layers.pending_new_layer.is_some());
    let panel = &app.tabs[i].layers;
    let names: Vec<_> = panel.layers.iter().map(|layer| layer.name.as_str()).collect();
    let zulu = names.iter().position(|name| *name == "ZULU").unwrap();
    assert_eq!(names[zulu + 1], "Layer2");
    assert!(app.cancel_layer_manager_edit());
    assert!(app.tabs[i].layers.pending_new_layer.is_none());
    let panel = &app.tabs[i].layers;
    let shown: Vec<_> = panel.visible_indices().iter()
        .map(|&idx| panel.layers[idx].name.as_str())
        .collect();
    assert_eq!(shown, ["ALPHA"]);

    // The current layer named in another case is still the row above, and a
    // rename started on it keeps its row although the search leaves it out.
    app.set_current_layer_name(i, "zulu").unwrap();
    assert_eq!(app.tabs[i].active_layer, "ZULU");
    let _ = app.on_layer_new();
    let _ = app.update(crate::app::Message::Layer(crate::ui::window::layers::LayerMsg::RenameStart("ZULU".into())));
    let panel = &app.tabs[i].layers;
    assert!(panel.pending_new_layer.is_none());
    let shown: Vec<_> = panel.visible_indices().iter()
        .map(|&idx| panel.layers[idx].name.as_str())
        .collect();
    assert_eq!(shown, ["ALPHA", "ZULU"]);
}

#[test]
fn layer_rename_allows_ascii_case_only_change() {
    let mut app = app_with_editing_layer();
    let i = app.active_tab;
    let old_name = app.tabs[i].layers.edit_buf.clone();
    rename_layer(&mut app, &old_name, "TEST");
    let handle = app.tabs[i]
        .scene
        .session.document
        .layers
        .get("TEST")
        .unwrap()
        .handle;

    rename_layer(&mut app, "TEST", "test");

    let layer = app.tabs[i].scene.session.document.layers.get("test").unwrap();
    assert_eq!(layer.name, "test");
    assert_eq!(layer.handle, handle);
}

#[test]
fn layer_rename_allows_unicode_case_only_change() {
    let mut app = app_with_editing_layer();
    let i = app.active_tab;
    let old_name = app.tabs[i].layers.edit_buf.clone();
    rename_layer(&mut app, &old_name, "é");

    rename_layer(&mut app, "é", "É");

    assert_eq!(
        app.tabs[i].scene.session.document.layers.get("É").unwrap().name,
        "É"
    );
}

#[test]
fn current_layer_rename_updates_name_and_allocated_handle() {
    let mut app = app_with_editing_layer();
    let i = app.active_tab;
    let old_name = app.tabs[i]
        .layers
        .editing
        .clone()
        .expect("new layer is being edited");
    let idx = app.tabs[i]
        .layers
        .layers
        .iter()
        .position(|l| l.name == old_name)
        .expect("editing layer in panel");
    app.tabs[i]
        .scene
        .session.document
        .layers
        .get_mut(&old_name)
        .unwrap()
        .handle = Handle::NULL;
    app.tabs[i].layers.selected = Some(idx);
    let _ = app.on_layer_set_current();

    rename_layer(&mut app, &old_name, "Renamed");

    let layer = app.tabs[i].scene.session.document.layers.get("Renamed").unwrap();
    assert!(layer.handle.is_valid());
    assert_eq!(app.tabs[i].active_layer, "Renamed");
    assert_eq!(app.tabs[i].layers.current_layer, "Renamed");
    assert_eq!(app.ribbon.active_layer, "Renamed");
    assert_eq!(
        app.tabs[i].scene.session.document.header.current_layer_name,
        "Renamed"
    );
    assert_eq!(
        app.tabs[i].scene.session.document.header.current_layer_handle,
        layer.handle
    );
}

#[test]
fn layer_rename_undo_redo_restores_active_layer() {
    let mut app = app_with_editing_layer();
    let i = app.active_tab;
    let old_name = app.tabs[i]
        .layers
        .editing
        .clone()
        .expect("new layer is being edited");
    let idx = app.tabs[i]
        .layers
        .layers
        .iter()
        .position(|l| l.name == old_name)
        .expect("editing layer in panel");
    app.tabs[i].layers.selected = Some(idx);
    let _ = app.on_layer_set_current();

    rename_layer(&mut app, &old_name, "Renamed");
    app.undo_active_tab();

    assert!(app.tabs[i].scene.session.document.layers.contains(&old_name));
    assert_eq!(app.tabs[i].active_layer, old_name);
    assert_eq!(app.ribbon.active_layer, app.tabs[i].active_layer);

    app.redo_active_tab();

    assert!(app.tabs[i].scene.session.document.layers.contains("Renamed"));
    assert_eq!(app.tabs[i].active_layer, "Renamed");
    assert_eq!(app.ribbon.active_layer, "Renamed");
}

#[test]
fn layer_rename_keeps_independent_current_layer_mirrors() {
    let mut app = app_with_editing_layer();
    let i = app.active_tab;
    let old_name = app.tabs[i].layers.edit_buf.clone();
    rename_layer(&mut app, &old_name, "A");
    let _ = app.on_layer_new();
    let b_name = app.tabs[i]
        .layers
        .editing
        .clone()
        .expect("new layer is being edited");
    let b_idx = app.tabs[i]
        .layers
        .layers
        .iter()
        .position(|l| l.name == b_name)
        .expect("editing layer in panel");
    app.tabs[i].layers.selected = Some(b_idx);
    let _ = app.on_layer_set_current();
    let header_name = app.tabs[i].scene.session.document.header.current_layer_name.clone();
    let header_handle = app.tabs[i].scene.session.document.header.current_layer_handle;
    app.tabs[i].active_layer = "A".to_string();

    rename_layer(&mut app, "A", "Renamed");

    assert_eq!(app.tabs[i].active_layer, "Renamed");
    assert_eq!(
        app.tabs[i].scene.session.document.header.current_layer_name,
        header_name
    );
    assert_eq!(
        app.tabs[i].scene.session.document.header.current_layer_handle,
        header_handle
    );
}

#[test]
fn layer_rename_updates_mixed_case_entity_references() {
    let mut app = app_with_editing_layer();
    let i = app.active_tab;
    let old_name = app.tabs[i].layers.edit_buf.clone();
    rename_layer(&mut app, &old_name, "TEST");
    let mut line = Line::new();
    line.common.layer = "test".to_string();
    let handle = app.tabs[i].scene.add_entity(EntityType::Line(line));
    app.tabs[i]
        .scene
        .invalidate_layer_dependencies(&["TEST".to_string()]);

    rename_layer(&mut app, "TEST", "Renamed");

    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .layer,
        "Renamed"
    );
    let epoch = app.tabs[i].scene.epochs.geometry_epoch;
    app.tabs[i]
        .scene
        .invalidate_layer_dependencies(&["Renamed".to_string()]);
    assert_ne!(app.tabs[i].scene.epochs.geometry_epoch, epoch);
}
