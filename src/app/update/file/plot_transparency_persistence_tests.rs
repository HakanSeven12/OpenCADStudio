//! "Plot transparency" belongs to the layout and to the named page setup: it
//! is stored with them, comes back with them and goes along when they are
//! copied.

use super::*;
use serde_json::{json, Value};

/// A drawing with Layout1 open and the Plot dialog on it.
fn app_on_layout() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    switch(&mut app, "Layout1");
    let _ = app.on_plot_dialog_open();
    app
}

fn switch(app: &mut OpenCADStudio, layout: &str) {
    let _ = app.update(Message::Layout(crate::ui::messages::LayoutMsg::Switch(
        layout.into(),
    )));
}

fn layout_plots_transparency(app: &OpenCADStudio, layout: &str) -> bool {
    let session = &app.tabs[app.active_tab].scene.session;
    let ps = session.plot_settings_for(layout).expect("the layout is there");
    crate::scene::plot_transparency(&session.document, ps.handle)
}

fn setup_plots_transparency(app: &OpenCADStudio, name: &str) -> bool {
    let scene = &app.tabs[app.active_tab].scene;
    let ps = scene.page_setup_get(name).expect("the page setup is there");
    crate::scene::plot_transparency(&scene.session.document, ps.handle)
}

/// Set the tick and press "Apply to layout".
fn apply(app: &mut OpenCADStudio, transparency: bool) {
    app.plot_ui.plot_dialog.transparency = transparency;
    app.apply_plot_page_settings();
}

#[test]
fn the_tick_is_stored_in_the_layout_and_read_back_by_the_dialog() {
    let mut app = app_on_layout();
    assert!(!app.plot_ui.plot_dialog.transparency);
    apply(&mut app, true);
    assert!(layout_plots_transparency(&app, "Layout1"));
    assert!(!layout_plots_transparency(&app, "Model"));

    // Reopening on the same layout keeps the dialog's own values, so go by
    // way of the model.
    switch(&mut app, "Model");
    let _ = app.on_plot_dialog_open();
    assert!(!app.plot_ui.plot_dialog.transparency, "the model has its own");
    switch(&mut app, "Layout1");
    let _ = app.on_plot_dialog_open();
    assert!(app.plot_ui.plot_dialog.transparency, "the dialog reads it");

    apply(&mut app, false);
    assert!(!layout_plots_transparency(&app, "Layout1"));
    let document = &app.tabs[app.active_tab].scene.session.document;
    let layout = app.tabs[app.active_tab]
        .scene
        .session
        .plot_settings_for("Layout1")
        .unwrap()
        .handle;
    assert!(
        document.object_xdata(layout).is_none(),
        "nothing is left behind"
    );
}

/// A request as the bridge sends it.
fn control(app: &mut OpenCADStudio, mut op: Value) -> Value {
    let state = app.control_state();
    op["protocol"] = json!(1);
    op["document_id"] = state["document_id"].clone();
    op["revision"] = state["revision"].clone();
    op["client_id"] = json!("test");
    op["request_id"] = json!(format!("plot-transparency-{}", state["revision"]));
    let (response, task) = app.control_request(op);
    let _ = app.drive_headless_task(task);
    response
}

#[test]
fn undo_and_redo_carry_the_tick() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    switch(&mut app, "Layout1");
    let reply = control(
        &mut app,
        json!({"op":"page_setup_set","layout":"Layout1","transparency":true}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(layout_plots_transparency(&app, "Layout1"));
    let reply = control(&mut app, json!({"op":"run","cmd":"UNDO"}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(!layout_plots_transparency(&app, "Layout1"), "undone: {reply}");
    let reply = control(&mut app, json!({"op":"run","cmd":"REDO"}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(layout_plots_transparency(&app, "Layout1"), "redone");
}

#[test]
fn it_survives_a_dxf_and_a_dwg_round_trip() {
    let dir = std::env::temp_dir().join(format!("ocs-plot-transparency-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = app_on_layout();
    apply(&mut app, true);
    app.save_dialog_page_setup("See-through");
    app.plot_ui.plot_dialog.transparency = false;
    app.save_dialog_page_setup("Opaque");
    for file in ["sheet.dxf", "sheet.dwg"] {
        let path = dir.join(file);
        let save = serde_json::json!({"op":"save","path":path}).to_string();
        let reply = app.automation_op(&save);
        assert_eq!(reply["ok"], true, "{reply}");
        let document = crate::io::load_file(&path).unwrap();
        let layout = document
            .objects
            .values()
            .find_map(|object| match object {
                document::objects::ObjectType::Layout(l) if l.name == "Layout1" => Some(l.handle),
                _ => None,
            })
            .unwrap();
        assert!(crate::scene::plot_transparency(&document, layout), "{file}");
        let setups: Vec<(String, bool)> = crate::scene::document_page_setups(&document)
            .into_iter()
            .map(|(name, setup)| (name, setup.transparency))
            .collect();
        assert_eq!(
            setups,
            [("See-through".into(), true), ("Opaque".into(), false)],
            "{file}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn named_setups_keep_it_and_choosing_one_sets_the_tick() {
    let mut app = app_on_layout();
    app.plot_ui.plot_dialog.transparency = true;
    app.save_dialog_page_setup("See-through");
    app.plot_ui.plot_dialog.transparency = false;
    app.save_dialog_page_setup("Opaque");
    assert!(setup_plots_transparency(&app, "See-through"));
    assert!(!setup_plots_transparency(&app, "Opaque"));

    app.select_page_setup("See-through");
    assert!(app.plot_ui.plot_dialog.transparency);
    app.select_page_setup("Opaque");
    assert!(!app.plot_ui.plot_dialog.transparency);
}

#[test]
fn page_setups_and_copied_layouts_carry_it_from_the_command_line() {
    let mut app = app_on_layout();
    apply(&mut app, true);
    let _ = app.run_command_line("-PAGESETUP SAVE Kept");
    assert!(setup_plots_transparency(&app, "Kept"));

    apply(&mut app, false);
    let _ = app.run_command_line("-PAGESETUP APPLY Kept");
    assert!(layout_plots_transparency(&app, "Layout1"));

    let _ = app.copy_layout_named("Layout1".into(), Some("Copy".into()));
    assert!(layout_plots_transparency(&app, "Copy"));
}

#[test]
fn the_page_setup_operations_read_and_set_it() {
    let mut app = app_on_layout();
    let read = |app: &OpenCADStudio| {
        let scene = &app.tabs[app.active_tab].scene;
        let reply = crate::app::control::sheets::page_setup_read(scene, "Layout1").unwrap();
        reply["page_setup"]["transparency"].clone()
    };
    assert_eq!(read(&app), false);
    let reply = control(
        &mut app,
        json!({"op":"page_setup_set","layout":"Layout1","transparency":true}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(read(&app), true);
    // A change of something else leaves it.
    let reply = control(
        &mut app,
        json!({"op":"page_setup_set","layout":"Layout1","offset_x":5.0}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(read(&app), true);
}
