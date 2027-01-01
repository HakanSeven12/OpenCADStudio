//! Files handed over to a running session.

use super::*;

#[test]
fn handing_over_an_already_open_drawing_switches_to_its_tab() {
    // Double-clicking a drawing that is already open should land on the tab
    // showing it, not load a second copy of the same file.
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let path = std::env::temp_dir().join("ocs_already_open.dwg");
    std::fs::write(&path, b"x").unwrap();
    let canon = std::fs::canonicalize(&path).unwrap();

    // Two tabs, the second holding the drawing; leave the first active.
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs.len() - 1;
    app.tabs[target].current_path = Some(canon.clone());
    app.active_tab = 0;

    let _ = app.update(Message::FileOpen(FileOpenMsg::OpenExternal(canon.clone())));
    assert_eq!(app.active_tab, target, "should have switched to the tab");
    assert!(
        app.file_jobs.opening.is_none(),
        "an already-open drawing must not start a load"
    );
    assert!(
        app.pending.pending_opens.is_empty(),
        "and must not queue one either"
    );

    // The same file spelled differently (a `..` hop) is still the same file.
    let indirect = canon.parent().unwrap().join("..").join(
        canon
            .strip_prefix(canon.parent().unwrap().parent().unwrap())
            .unwrap(),
    );
    app.active_tab = 0;
    let _ = app.update(Message::FileOpen(FileOpenMsg::OpenExternal(indirect)));
    assert_eq!(
        app.active_tab, target,
        "an unresolved spelling of the same path must still match the tab"
    );
    assert!(app.file_jobs.opening.is_none(), "still no second load");

    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_missing_fonts_prompt_survives_a_second_drawing_opened_after_it() {
    // Several drawings dropped at once open one after another. Each one
    // that lacks fonts asks for them, and the second one's prompt used to
    // close the first's and then itself: the prompt is a tool of its
    // drawing, and leaving that drawing closed every open tool of its
    // kind, the fresh one included.
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    let dir = std::env::temp_dir();
    let (a, b) = (dir.join("ocs_mf_a.dwg"), dir.join("ocs_mf_b.dwg"));
    std::fs::write(&a, b"x").unwrap();
    std::fs::write(&b, b"x").unwrap();
    let finish = |app: &mut OpenCADStudio, path: &std::path::Path| {
        let id = app
            .file_jobs.opening
            .as_ref()
            .map(|o| o.id)
            .expect("an open in flight");
        let mut doc = document::CadDocument::default();
        let mut style = document::tables::TextStyle::new("GONE");
        style.font_file = "ocs_no_such_font.shx".into();
        doc.text_styles.add(style).unwrap();
        doc.source_path = Some(path.to_string_lossy().into_owned());
        let doc: document::Document = doc.into();
        let caches = crate::scene::build_derived_caches_with_progress(&doc, &|_| {}, None);
        app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileOpened(
            id,
            Ok(Box::new(("x".into(), path.to_path_buf(), doc, caches, None))),
        )))
    };
    let prompt_open = |app: &OpenCADStudio| {
        app.active_modal == Some(crate::app::ModalKind::MissingFonts)
            || app.tool_open(crate::app::ModalKind::MissingFonts)
    };

    let _ = app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileDropped(a.clone())));
    let _ = app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileDropped(b.clone())));
    assert_eq!(app.pending.pending_opens.front(), Some(&b), "the second drop waits");

    let _ = finish(&mut app, &a);
    assert!(prompt_open(&app), "the first drawing asks for its fonts");

    // The queue hands the second drawing over once the first is in.
    let _ = app.update_root(Message::FileOpen(FileOpenMsg::OpenExternal(b.clone())));
    let _ = finish(&mut app, &b);
    assert!(
        prompt_open(&app),
        "the second drawing's prompt must still be up"
    );
    assert!(app.missing_fonts_ui.missing_fonts.is_some());

    let _ = std::fs::remove_file(&a);
    let _ = std::fs::remove_file(&b);
}

#[test]
fn a_second_handoff_queues_instead_of_displacing_the_first() {
    // `opening` is one slot, and `on_file_opened` drops any result that
    // arrives once it is clear — so without the queue, two drawings handed
    // over at the same moment (select several files in a file manager: one
    // process each, all arriving together) would leave one tab and silently
    // lose the rest.
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    // Any existing file will do: OpenRecent only stats it, and the actual
    // load is an async Task this test drops.
    let dir = std::env::temp_dir();
    let (a, b) = (dir.join("ocs_si_a.dwg"), dir.join("ocs_si_b.dwg"));
    std::fs::write(&a, b"x").unwrap();
    std::fs::write(&b, b"x").unwrap();

    let _ = app.update(Message::FileOpen(FileOpenMsg::OpenExternal(a.clone())));
    assert!(
        app.file_jobs.opening.is_some(),
        "first handoff should start an open, not queue"
    );
    assert!(app.pending.pending_opens.is_empty(), "nothing to queue yet");

    let _ = app.update(Message::FileOpen(FileOpenMsg::OpenExternal(b.clone())));
    assert_eq!(
        app.pending.pending_opens.len(),
        1,
        "second handoff arriving mid-open must queue, not be dropped"
    );
    assert_eq!(app.pending.pending_opens.front(), Some(&b));

    // A failed drawing pauses the queue while its recovery report is shown.
    let open_id = app.file_jobs.opening.as_ref().map(|opening| opening.id).unwrap();
    let _ = app.update(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileOpened(open_id, Err("boom".into()))));
    assert!(
        app.active_modal == Some(crate::app::ModalKind::Recovery),
        "failed open should show its recovery report"
    );
    assert_eq!(
        app.pending.pending_opens.len(),
        1,
        "queued drawing should wait until the report is acknowledged"
    );
    let _ = app.update(Message::Recovery(RecoveryMsg::Close));
    assert!(
        app.pending.pending_opens.is_empty(),
        "closing the report must release the queued drawing"
    );

    let _ = std::fs::remove_file(&a);
    let _ = std::fs::remove_file(&b);
}

#[test]
fn saving_over_an_existing_drawing_succeeds() {
    for (label, pre_existing) in [("new path", false), ("existing drawing", true)] {
        let path = std::env::temp_dir().join(format!(
            "ocs_save_over_{}_{}.dxf",
            std::process::id(),
            pre_existing,
        ));
        let _ = std::fs::remove_file(&path);
        if pre_existing {
            std::fs::write(&path, b"a previous drawing").unwrap();
        }

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let p = path.to_string_lossy().replace('\\', "\\\\");
        let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
        assert_eq!(saved["ok"], true, "{label}: {}", saved["error"]);
        let saved_again = app.automation_op(r#"{"op":"save"}"#);
        assert_eq!(
            saved_again["ok"], true,
            "normal save: {}",
            saved_again["error"]
        );

        drop(app);
        let sidecar = path.with_file_name(format!(
            ".{}.ocs.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(sidecar);
        let _ = std::fs::remove_file(&path);
    }
}

#[test]
fn save_then_open_round_trips() {
    let mut app = OpenCADStudio::new_for_test();
    let path =
        std::env::temp_dir().join(format!("ocs_automation_test_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let p = path.to_string_lossy().replace('\\', "\\\\");
    app.automation_op(r#"{"op":"new"}"#);
    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#))["ok"],
        true
    );
    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#))["ok"],
        true
    );
    drop(app);
    let sidecar = path.with_file_name(format!(
        ".{}.ocs.lock",
        path.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn open_finalizes_like_the_ui_open_path() {
    let mut app = OpenCADStudio::new_for_test();
    let stale = document::Handle::from(9999);
    app.tabs[app.active_tab].scene.models.solid_models.insert(
        stale,
        ocs_solid::model::make_box([0.0; 3], [1.0; 3]).unwrap(),
    );
    let path = std::env::temp_dir().join(format!(
        "ocs_automation_finalize_test_{}.dxf",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);

    let mut doc = document::Document::new();
    let mut good = document::entities::Circle::new();
    good.center = document::types::Vector3::new(5.0, 5.0, 0.0);
    good.radius = 2.0;
    doc.add_entity(document::EntityType::Circle(good)).unwrap();
    let bytes = crate::io::save_to_bytes(&doc, "dxf", doc.version).expect("save the fixture");
    std::fs::write(&path, bytes).unwrap();

    let p = path.to_string_lossy().replace('\\', "\\\\");
    let result = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
    assert_eq!(result["ok"], true, "{}", result["error"]);
    assert_eq!(result["total"], 1);

    let i = app.active_tab;
    assert!(!app.tabs[i].scene.models.solid_models.contains_key(&stale));
    assert_eq!(
        app.tabs[i].scene.models.material_base_dir.as_deref(),
        path.parent()
    );
    assert!(
        app.tabs[i].scene.session.document.source_path.is_some(),
        "automation open must run the same finalization as a path-based open, which sets source_path (load_bytes alone never does)"
    );

    app.tabs[i].scene.models.solid_models.insert(
        stale,
        ocs_solid::model::make_box([0.0; 3], [1.0; 3]).unwrap(),
    );
    assert_eq!(app.automation_op(r#"{"op":"new"}"#)["ok"], true);
    assert!(app.tabs[i].scene.models.solid_models.is_empty());
    assert!(app.tabs[i].scene.models.material_base_dir.is_none());

    drop(app);
    let _ = std::fs::remove_file(&path);
}
