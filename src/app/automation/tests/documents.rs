//! Opening, exporting and plotting drawings.

use super::*;

#[test]
fn envelope_mutations_work_headless_without_a_session_id() {
    // The --serve path never hands out a descriptor, so its clients send
    // envelope requests with no session_id; only a *wrong* one is refused.
    // Mutations still address the active document explicitly.
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"run","request_id":"env-1","document_id":{doc},"cmd":"LINE 0,0 10,10"}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["status"], "completed");
    let summary = app.automation_op(r#"{"op":"entities"}"#);
    assert_eq!(summary["total"], 1);
    // A wrong session_id is still rejected.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"run","request_id":"env-2","session_id":"deadbeef","document_id":{doc},"cmd":"LINE 0,0 1,1"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "session_changed");
}

#[test]
fn wblock_op_writes_selected_handles_to_a_new_drawing() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let query = app.automation_op(r#"{"op":"query","detail":"summary"}"#);
    let handles: Vec<String> = query["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
        .collect();

    let path = std::env::temp_dir().join(format!("ocs_wblock_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let p = path.to_string_lossy().replace('\\', "\\\\");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"wblock","request_id":"wb-1","document_id":{doc},"path":"{p}","handles":[{}]}}"#,
        handles.join(",")
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["entities"], 2);
    assert_eq!(r["status"], "completed");

    // Reopening the export holds exactly the wblocked entities.
    let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
    assert_eq!(opened["ok"], true, "{}", opened["error"]);
    assert_eq!(opened["total"], 2);
    drop(app);
    let sidecar = path.with_file_name(format!(
        ".{}.ocs.lock",
        path.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn open_op_keeps_orthomode_through_save() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.ortho_mode = true;
    let path = std::env::temp_dir().join(format!("ocs_ortho_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let p = path.to_string_lossy().replace('\\', "\\\\");
    // Written straight from the document, not through save's stamping.
    crate::io::save(&app.tabs[i].scene.session.document, &path).unwrap();

    let mut app = OpenCADStudio::new_for_test();
    let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
    assert_eq!(opened["ok"], true, "{}", opened["error"]);
    let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
    assert_eq!(saved["ok"], true, "{}", saved["error"]);
    let reopened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
    assert_eq!(reopened["ok"], true, "{}", reopened["error"]);
    let i = app.active_tab;
    assert!(app.tabs[i].scene.session.document.header.ortho_mode);
    drop(app);
    let sidecar = path.with_file_name(format!(
        ".{}.ocs.lock",
        path.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(&path);
}

/// A drawing with lines near UTM coordinates at elevation 600, a paper
/// layout, and two UCSs: the header's (moved onto the drawing and turned
/// -6.55°, as a file keeps it when it was saved while working inside a
/// paper viewport with its own UCS) and the `*Active` VPORT's world UCS.
/// Saved to a temporary DXF and opened in a fresh app.
fn open_drawing_with_header_and_active_vport_ucs(
    tag: &str,
    saved_in_model: bool,
    vport_keeps_its_ucs: bool,
) -> (OpenCADStudio, std::path::PathBuf) {
    use document::types::Vector3;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let angle = (-6.55_f64).to_radians();
    doc.header.model_space_ucs_origin = Vector3::new(350795.8164, 6297121.3087, 605.113);
    doc.header.model_space_ucs_x_axis = Vector3::new(angle.cos(), angle.sin(), 0.0);
    doc.header.model_space_ucs_y_axis = Vector3::new(-angle.sin(), angle.cos(), 0.0);
    doc.header.show_model_space = saved_in_model;
    for v in doc.vports.iter_mut() {
        if v.name.trim_start_matches('*').eq_ignore_ascii_case("active") {
            v.ucs_per_viewport = vport_keeps_its_ucs;
            v.ucs_origin = Vector3::ZERO;
            v.ucs_x_axis = Vector3::UNIT_X;
            v.ucs_y_axis = Vector3::UNIT_Y;
        }
    }
    for k in 0..=20 {
        let x = 350000.0 + 100.0 * k as f64;
        let mut line = document::entities::Line::new();
        line.start = Vector3::new(x, 6297000.0, 600.0);
        line.end = Vector3::new(x, 6298000.0, 600.0);
        doc.add_entity(document::EntityType::Line(line)).unwrap();
    }
    doc.add_layout("Sheet").unwrap();
    let path = std::env::temp_dir().join(format!("ocs_ucs_{tag}_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    crate::io::save(&app.tabs[i].scene.session.document, &path).unwrap();

    let mut app = OpenCADStudio::new_for_test();
    let p = path.to_string_lossy().replace('\\', "\\\\");
    let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
    assert_eq!(opened["ok"], true, "{}", opened["error"]);
    (app, path)
}

/// To the sheet and back to Model, as a user opening the drawing does.
fn switch_to_model(app: &mut OpenCADStudio) {
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    for (k, name) in ["Sheet", "Model"].iter().enumerate() {
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"layout_activate","request_id":"la-{k}","document_id":{doc},"name":"{name}"}}"#
        ));
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(app.tabs[app.active_tab].scene.session.current_layout, *name);
    }
}

fn remove_with_sidecar(path: &std::path::Path) {
    let sidecar = path.with_file_name(format!(
        ".{}.ocs.lock",
        path.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(path);
}

// Saved in a layout, the header holds the UCS of the paper viewport worked
// in last; the Model tab has its own in the `*Active` VPORT, which keeps
// one (UCSVP). Model opens in that one, so a window typed in world
// coordinates lands on the drawing instead of off in the turned UCS.
#[test]
fn a_drawing_saved_in_a_layout_opens_model_in_its_active_vport_ucs() {
    let (mut app, path) = open_drawing_with_header_and_active_vport_ucs("layout", false, true);
    assert!(!app.tabs[app.active_tab].scene.session.document.header.show_model_space);
    switch_to_model(&mut app);
    let i = app.active_tab;
    assert!(
        app.tabs[i].active_ucs.is_none(),
        "Model took the header UCS of a paper viewport: {:?}",
        app.tabs[i].active_ucs.as_ref().map(|u| (u.origin, u.x_axis))
    );
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 900.0);
    let r = app.automation_op(r#"{"op":"run","cmd":"ZOOM W 350000,6297000 352000,6298000"}"#);
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let target = app.tabs[i].scene.view_state.camera.borrow().target;
    assert!(
        (target.x - 351000.0).abs() < 1.0 && (target.y - 6297500.0).abs() < 1.0,
        "ZOOM W framed {target:?}, not the window"
    );
    drop(app);
    remove_with_sidecar(&path);
}

// Saved in Model, the header UCS is the Model tab's current one.
#[test]
fn a_drawing_saved_in_model_keeps_its_header_ucs() {
    let (app, path) = open_drawing_with_header_and_active_vport_ucs("model", true, true);
    let i = app.active_tab;
    assert_eq!(app.tabs[i].scene.session.current_layout, "Model");
    let ucs = app.tabs[i].active_ucs.as_ref().expect("the header UCS");
    assert!((ucs.origin.x - 350795.8164).abs() < 1e-3 && (ucs.origin.y - 6297121.3087).abs() < 1e-3);
    drop(app);
    remove_with_sidecar(&path);
}

// An `*Active` VPORT that keeps no UCS of its own follows the current
// (header) one, also when the drawing was saved in a layout.
#[test]
fn an_active_vport_without_its_own_ucs_follows_the_header_ucs() {
    let (mut app, path) = open_drawing_with_header_and_active_vport_ucs("noucsvp", false, false);
    switch_to_model(&mut app);
    let i = app.active_tab;
    let ucs = app.tabs[i].active_ucs.as_ref().expect("the header UCS");
    assert!((ucs.origin.x - 350795.8164).abs() < 1e-3 && (ucs.origin.y - 6297121.3087).abs() < 1e-3);
    drop(app);
    remove_with_sidecar(&path);
}

#[test]
fn wblock_op_exports_a_block_definition() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut line = document::entities::Line::new();
    line.start = document::types::Vector3::new(0.0, 0.0, 0.0);
    line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
    let handle = app.tabs[i]
        .scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .unwrap();
    let mut br = document::tables::BlockRecord::new("A_CPT");
    br.handle = app.tabs[i].scene.session.document.allocate_handle();
    br.entity_handles = vec![handle];
    app.tabs[i].scene.session.document.block_records.add(br).unwrap();
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();

    let path =
        std::env::temp_dir().join(format!("ocs_wblock_block_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let p = path.to_string_lossy().replace('\\', "\\\\");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"wblock","request_id":"wb-2","document_id":{doc},"path":"{p}","block":"A_CPT"}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["entities"], 1);

    let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
    assert_eq!(opened["total"], 1);
    drop(app);
    let sidecar = path.with_file_name(format!(
        ".{}.ocs.lock",
        path.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn wblock_op_rejects_bad_requests_without_touching_files() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"wblock","request_id":"wb-3","document_id":{doc},"path":"out.dxf"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "selection_required");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"wblock","request_id":"wb-4","document_id":{doc},"path":"out.dxf","handles":["ZZ"]}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "invalid_handle");
}

#[test]
fn plot_op_writes_a_pdf_of_model_space() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 100,80"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 50,40 20"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let path = std::env::temp_dir().join(format!("ocs_plot_{}.pdf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let p = path.to_string_lossy().replace('\\', "\\\\");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"plot","request_id":"plot-1","document_id":{doc},"path":"{p}"}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["pages"], 1);
    let bytes = std::fs::read(&path).expect("plotted pdf exists");
    assert!(bytes.starts_with(b"%PDF"), "not a PDF");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn plot_op_validates_layout_and_window_arguments() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let p = std::env::temp_dir()
        .join("ocs_plot_bad.pdf")
        .to_string_lossy()
        .replace('\\', "\\\\");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"plot","request_id":"plot-2","document_id":{doc},"path":"{p}","layout":"NOPE"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "layout_missing");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"plot","request_id":"plot-3","document_id":{doc},"path":"{p}","area":"window"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "window_required");
}
