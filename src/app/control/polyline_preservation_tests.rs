//! Production app control, editing/history, autosave and retaining-save acceptance.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_polyline_supplement_host_grip_history_and_preserving_save() {
    use crate::app::control::tests::request;
    use crate::app::OpenCADStudio;
    use document::{
        entities::{Polyline2D, Vertex2D},
        ifccad::*,
        Document, EntityType, Vector3,
    };
    use serde_json::json;
    fn approve_save_notices(app: &mut OpenCADStudio) {
        if app.pending.pending_conversion_save.is_some() {
            // Exercise the existing confirmation action, not an internal loss waiver.
            // Reject new/unexpected losses; preservation is still asserted exactly below.
            let known = [
                "a current annotation scale missing from the scale list: not converted",
                "classic POLYLINE source form and vertex IDs use a guarded supplement; original default/override presence remains unavailable",
            ];
            assert!(!app.save_warnings.conversion_losses.is_empty());
            assert!(
                app.save_warnings
                    .conversion_losses
                    .iter()
                    .all(|message| known.contains(&message.as_str())),
                "unexpected save notices: {:?}",
                app.save_warnings.conversion_losses
            );
            let confirm = app.on_conversion_loss_proceed();
            app.drive_headless_task(confirm).unwrap();
        }
        if app.pending.pending_ifccad_alpha_save.is_some() {
            let consent = app.on_ifccad_alpha_proceed();
            app.drive_headless_task(consent).unwrap();
        }
        assert!(app.pending.pending_conversion_save.is_none());
        assert!(app.pending.pending_ifccad_alpha_save.is_none());
    }
    fn live(app: &OpenCADStudio) -> &Polyline2D {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                EntityType::Polyline2D(p) => Some(p),
                _ => None,
            })
            .expect("restored A")
    }
    fn drawn_max_x(app: &OpenCADStudio) -> f64 {
        let scene = &app.tabs[app.active_tab].scene;
        scene
            .visible_block_bounds(scene.session.document.header.model_space_block_handle)
            .expect("production scene must draw the polylines")
            .1
            .x
    }
    let dir = std::env::temp_dir().join(format!(
        "ocs-polyline-supplement-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    eprintln!("preservation fixture directory: {}", dir.display());
    let input = dir.join("input.ifccad");
    let output = dir.join("saved.ifccad");
    let mut source = Document::new();
    let mut layer = document::tables::Layer::new("Current polyline");
    layer.handle = source.allocate_handle();
    source.layers.add(layer).unwrap();
    for y in [0., 16.] {
        let mut p = Polyline2D::new();
        p.vertices = [(0., y), (12., y), (12., y + 7.), (0., y + 7.)]
            .into_iter()
            .enumerate()
            .map(|(i, (x, y))| {
                let mut v = Vertex2D::new(Vector3::new(x, y, 0.));
                v.id = [17, 0, 23, 31][i];
                v
            })
            .collect();
        source.add_entity(EntityType::Polyline2D(Box::new(p))).unwrap();
    }
    let mut native = document::Ifccad.export_ifccad(&source).unwrap().drawing;
    let b_id = native.model.entities[1].id();
    let IfccadEntityKind::PlanarPolyline { vertices, .. } =
        &mut native.model.entities[1].as_native_mut().unwrap().kind
    else {
        panic!()
    };
    vertices.swap(0, 1);
    let original_b = native
        .preservation
        .as_ref()
        .unwrap()
        .records
        .iter()
        .find(|r| r.bindings[0].target == IfccadPreservationTarget::Entity(b_id))
        .unwrap()
        .clone();
    std::fs::write(&input, encode_ifccad_document(&native).unwrap().bytes()).unwrap();
    drop(source);
    drop(native);
    let mut app = OpenCADStudio::new_for_test();
    let req = |app: &mut OpenCADStudio, json| {
        let result = request(app, json);
        assert_eq!(result["ok"], true, "{result}");
    };
    req(&mut app, json!({"op":"open","path":input}));
    let i = app.active_tab;
    assert!(
        app.tabs[i]
            .ifccad_session
            .as_ref()
            .unwrap()
            .check_destination(&app.tabs[i].scene.session.document, "dwg")
            .is_err(),
        "CAD save must refuse B even while B has geometry"
    );
    assert!(app.tabs[i]
        .ifccad_session
        .as_ref()
        .unwrap()
        .blocked_entities()
        .is_empty());
    assert!((drawn_max_x(&app) - 12.0).abs() < 1e-9);
    let handle = live(&app).common.handle;
    req(
        &mut app,
        json!({"op":"select","handles":[format!("{handle:X}")]}),
    );
    req(
        &mut app,
        json!({"op":"property","field":"layer","value":"Current polyline"}),
    );
    assert_eq!(live(&app).common.layer, "Current polyline");
    req(
        &mut app,
        json!({"op":"grip_drag","handle":handle.to_string(),"grip_id":1,"point":[14.,2.,0.]}),
    );
    // The real drag projects through f32 screen coordinates. Capture the actual
    // committed CAD point; history and preserving readback must retain it exactly.
    let moved = live(&app).vertices[1].location;
    assert!((moved.x - 14.).abs() < 1e-5 && (moved.y - 2.).abs() < 1e-5);
    assert_eq!(moved.z, 0.);
    assert!((drawn_max_x(&app) - moved.x).abs() < 1e-5);
    req(&mut app, json!({"op":"undo"}));
    assert_eq!(live(&app).vertices[1].location, Vector3::new(12., 0., 0.));
    assert!((drawn_max_x(&app) - 12.0).abs() < 1e-9);
    req(&mut app, json!({"op":"redo"}));
    assert_eq!(live(&app).vertices[1].location, moved);
    assert_eq!(
        live(&app).vertices.iter().map(|v| v.id).collect::<Vec<_>>(),
        [17, 0, 23, 31]
    );
    assert!((drawn_max_x(&app) - moved.x).abs() < 1e-5);
    // A real filesystem failure must not consume the tab's retained B.
    let blocker = dir.join("not-a-directory");
    std::fs::write(&blocker, b"block the output parent").unwrap();
    let failed = blocker.join("failed.ifccad");
    let history_before_failure = app.command_line.history.len();
    app.prepare_native_save(i);
    let fail_task = app.queue_native_save(
        i,
        crate::app::NativeSave {
            path: failed.clone(),
            version: document::DxfVersion::AC1032,
            purpose: crate::app::SavePurpose::SaveAs,
            continuation: crate::app::SaveContinuation::None,
            set_current_path: true,
            // Force this new, artificial destination through the real writer rather
            // than failing early in external-change fingerprint capture.
            check_external_change: false,
        },
    );
    app.drive_headless_task(fail_task).unwrap();
    approve_save_notices(&mut app);
    assert!(
        app.command_line.history[history_before_failure..]
            .iter()
            .any(|entry| entry.kind == crate::ui::command_line::EntryKind::Error),
        "queued failure not reached: history={:?}, alpha={}, conversion={}, losses={:?}, thumbnail={}, main_window={}, jobs={}",
        app.command_line.history[history_before_failure..].iter().map(|e| &e.text).collect::<Vec<_>>(),
        app.pending.pending_ifccad_alpha_save.is_some(),
        app.pending.pending_conversion_save.is_some(),
        app.save_warnings.conversion_losses,
        app.pending.pending_native_thumbnail_save.is_some(),
        app.windows.main_window.is_some(),
        app.file_jobs.active_save_jobs.len()
    );
    assert!(app.file_jobs.active_save_jobs.is_empty());
    assert!(!failed.exists());
    assert_eq!(app.tabs[i].current_path.as_ref(), Some(&input));
    assert!(app.tabs[i].dirty, "failed save must leave edits dirty");
    assert!(app.tabs[i]
        .ifccad_session
        .as_ref()
        .unwrap()
        .check_destination(&app.tabs[i].scene.session.document, "dwg")
        .is_err());
    app.prefs.save_file_path = dir.join("recovery").to_string_lossy().into_owned();
    let copy = app.autosave_target(i);
    let autosave = app.on_autosave();
    app.drive_headless_task(autosave).unwrap();
    assert!(app.file_jobs.active_save_jobs.is_empty());
    let recovered = load_ifccad_cbor_bytes(&std::fs::read(&copy).unwrap(), Default::default()).unwrap();
    assert!(
        recovered.document().preservation.as_ref().unwrap().records.contains(&original_b),
        "the recovery copy keeps what a DWG could not"
    );
    app.prepare_native_save(i);
    let task = app.queue_native_save(
        i,
        crate::app::NativeSave {
            path: output.clone(),
            version: document::DxfVersion::AC1032,
            purpose: crate::app::SavePurpose::SaveAs,
            continuation: crate::app::SaveContinuation::None,
            set_current_path: true,
            check_external_change: true,
        },
    );
    app.drive_headless_task(task).unwrap();
    approve_save_notices(&mut app);
    assert!(output.exists(), "queued production Save As must finish");
    assert_eq!(app.tabs[i].current_path.as_ref(), Some(&output));
    assert!(!app.tabs[i].dirty);
    drop(app);
    let saved = std::fs::read(&output).unwrap();
    let saved = load_ifccad_bytes(&saved, Default::default()).unwrap();
    assert!(saved
        .document()
        .preservation
        .as_ref()
        .unwrap()
        .records
        .contains(&original_b));
    let mut reopened = OpenCADStudio::new_for_test();
    req(&mut reopened, json!({"op":"open","path":output}));
    assert_eq!(live(&reopened).vertices[1].location, moved);
    assert_eq!(live(&reopened).common.layer, "Current polyline");
    assert_eq!(
        live(&reopened)
            .vertices
            .iter()
            .map(|v| v.id)
            .collect::<Vec<_>>(),
        [17, 0, 23, 31]
    );
    assert_eq!(
        reopened.tabs[reopened.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, EntityType::LwPolyline(_)))
            .count(),
        1
    );
    assert!((drawn_max_x(&reopened) - moved.x).abs() < 1e-5);
    drop(reopened);
    for file in [&input, &output] {
        std::fs::remove_file(file).unwrap();
    }
    let _ = std::fs::remove_file(output.with_extension("bak"));
    std::fs::remove_file(blocker).unwrap();
    std::fs::remove_dir(dir.join("recovery")).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}
