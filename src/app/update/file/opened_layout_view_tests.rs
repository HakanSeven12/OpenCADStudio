//! A drawing opened into the tab of the drawing the app starts with keeps the
//! view its layout was saved with.
//!
//! The starting drawing's `Layout1` has never been opened, and a layout
//! opening for the first time is fitted to its page. The opened file's
//! `Layout1` is another layout: it has been opened and saved with its own view.

use crate::app::OpenCADStudio;
use document::EntityType;

const SAVED_CENTER: (f64, f64) = (1000.0, 2000.0);
const SAVED_HEIGHT: f64 = 50.0;

/// A drawing saved on `Layout1`, its sheet showing `SAVED_CENTER`,
/// `SAVED_HEIGHT` high: far from its page, which `Layout1` of a new drawing
/// has at the origin.
fn drawing_saved_on_layout1(path: &std::path::Path) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.set_current_layout("Layout1".to_string());
    // Saved without a viewport onto the model, so one added on opening shows.
    scene.layout_setup.create_viewport = false;
    scene.restore_saved_camera();
    let sheet = scene.current_layout_sheet_viewport_handle();
    match scene.session.document.get_entity_mut(sheet) {
        Some(EntityType::Viewport(viewport)) => {
            // The view centre is measured from the view target.
            viewport.view_target = document::types::Vector3::new(0.0, 0.0, 0.0);
            viewport.view_center.x = SAVED_CENTER.0;
            viewport.view_center.y = SAVED_CENTER.1;
            viewport.view_height = SAVED_HEIGHT;
        }
        _ => panic!("Layout1 has its sheet viewport once opened"),
    }
    scene.session.document.header.show_model_space = false;
    crate::io::set_saved_active_layout(&mut scene.session.document, "Layout1");
    crate::io::save(&scene.session.document, path).expect("save the fixture");
}

/// Open `path` the way the File > Open worker hands a parsed drawing over.
fn open(app: &mut OpenCADStudio, path: &std::path::Path) {
    app.file_jobs.opening = Some(crate::app::OpenProgress {
        id: 11,
        name: "saved_on_layout1.dxf".to_string(),
        source_path: Some(path.to_path_buf()),
        size_bytes: 0,
        state: std::sync::Arc::new(crate::io::OpenProgressState::new(
            crate::app::OPEN_PHASE_CACHING,
        )),
        started: std::time::Instant::now(),
        recovery_error: None,
        recovery_read_stats: None,
        fingerprint: None,
    });
    let bytes = std::fs::read(path).expect("read the fixture back");
    let document = crate::io::load_bytes_finalized(path, bytes).expect("parse the fixture");
    let caches = crate::scene::build_derived_caches_with_progress(&document, &|_| {}, None);
    let _ = app.update(crate::app::Message::DocumentFile(
        crate::ui::messages::DocumentFileMsg::FileOpened(
            11,
            Ok(Box::new((
                "saved_on_layout1.dxf".to_string(),
                path.to_path_buf(),
                document,
                caches,
                None,
            ))),
        ),
    ));
}

#[test]
fn a_drawing_opened_over_the_starting_drawing_keeps_its_layout_view() {
    let path = std::env::temp_dir().join(format!(
        "ocs_saved_on_layout1_{}.dxf",
        std::process::id()
    ));
    drawing_saved_on_layout1(&path);

    // The app's starting drawing, whose Layout1 was never opened.
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    open(&mut app, &path);
    let _ = std::fs::remove_file(&path);

    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(scene.session.current_layout, "Layout1", "the drawing opens on its saved layout");
    let sheet = scene.current_layout_sheet_viewport_handle();
    let Some(EntityType::Viewport(viewport)) = scene.session.document.get_entity(sheet) else {
        panic!("the opened Layout1 keeps its sheet viewport");
    };
    let shown = (viewport.view_center.x, viewport.view_center.y, viewport.view_height);
    assert!(
        (shown.0 - SAVED_CENTER.0).abs() < 1e-6
            && (shown.1 - SAVED_CENTER.1).abs() < 1e-6
            && (shown.2 - SAVED_HEIGHT).abs() < 1e-6,
        "Layout1 shows its saved view ({:?}, {SAVED_HEIGHT} high), not {shown:?}",
        SAVED_CENTER
    );
    assert!(
        scene.layout_content_viewports().is_empty(),
        "opening the drawing added a viewport to its Layout1"
    );
    let camera = scene.view_state.camera.borrow();
    let target = camera.target;
    assert!(
        (f64::from(target.x) - SAVED_CENTER.0).abs() < 1e-3
            && (f64::from(target.y) - SAVED_CENTER.1).abs() < 1e-3,
        "the view on screen is the saved one, not one centred at {target:?}"
    );
}

/// A drawing saved on a sheet by a program that keeps no current tab (CTAB)
/// opens on that sheet: the one used last is drawn by the `*Paper_Space` block,
/// whatever its place among the tabs.
#[test]
fn a_drawing_without_a_current_tab_opens_on_the_sheet_it_was_saved_on() {
    for format in ["dwg", "dxf"] {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        document.add_layout("Cover").expect("add a sheet");
        for object in document.objects.values_mut() {
            if let document::objects::ObjectType::Layout(layout) = object {
                match layout.name.as_str() {
                    "Cover" => layout.tab_order = 1,
                    "Layout1" => layout.tab_order = 2,
                    _ => {}
                }
            }
        }
        document.header.show_model_space = false;
        let name = format!("ocs_without_ctab_{}.{format}", std::process::id());
        let path = std::env::temp_dir().join(name);
        crate::io::save(document, &path).expect("save the fixture");

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        open(&mut app, &path);
        let _ = std::fs::remove_file(&path);
        let scene = &app.tabs[app.active_tab].scene;
        assert_eq!(scene.layout_names(), ["Model", "Cover", "Layout1"], "{format}");
        assert_eq!(scene.session.current_layout, "Layout1", "{format}");
    }
}
