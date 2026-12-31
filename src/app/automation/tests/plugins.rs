//! Plugin operations, panels and notifications.

use super::*;

#[test]
fn opening_a_dxf_draws_at_its_saved_annotation_scale() {
    let mut document = document::Document::new();
    let scale = document::objects::Scale::new("1:100", 1.0, 100.0);
    crate::scene::annotative::ensure_scale_object(&mut document, &scale);
    document.header.current_annotation_scale = "1:100".to_string();
    let bytes =
        crate::io::save_to_bytes(&document, "dxf", document::DxfVersion::AC1027).expect("save");
    let path = std::env::temp_dir().join(format!(
        "ocs_saved_annotation_scale_{}.dxf",
        std::process::id()
    ));
    std::fs::write(&path, bytes).expect("write");

    let mut app = OpenCADStudio::new_for_test();
    let request = serde_json::json!({"op": "open", "path": path}).to_string();
    let opened = app.automation_op(&request);
    let _ = std::fs::remove_file(&path);
    assert_eq!(opened["ok"], true, "{opened}");

    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(scene.session.document.header.current_annotation_scale, "1:100");
    assert!((scene.display_settings.annotation_scale - 100.0).abs() < 1e-3);
}

#[test]
fn ifc_xref_timestamps_belong_to_one_automation_drawing() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    let path = std::env::temp_dir().join(format!(
        "ocs_xref_drawing_swap_{}.dxf",
        std::process::id()
    ));
    let bytes = crate::io::save_to_bytes(
        &document::Document::new(),
        "dxf",
        document::DxfVersion::AC1027,
    )
    .expect("save");
    std::fs::write(&path, bytes).expect("write");
    for request in [
        serde_json::json!({"op": "new"}),
        serde_json::json!({"op": "open", "path": path}),
    ] {
        let i = app.active_tab;
        app.tabs[i].xref_stat_cache.insert(0x176f, std::time::SystemTime::now());
        let result = app.automation_op(&request.to_string());
        assert_eq!(result["ok"], true, "{result}");
        assert!(app.tabs[i].xref_stat_cache.0.is_empty());
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn clayer_command_sets_layer_used_by_new_geometry() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LAYER NEW Annotations"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CLAYER Annotations"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let lines = app.automation_op(r#"{"op":"query","type":"Line"}"#);
    assert_eq!(lines["entities"][0]["layer"], "Annotations");
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn built_in_edits_advance_plugin_document_fingerprint_once() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let before = app.plugin_ui.last_plugin_document.expect("new drawing published");
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let after = app.plugin_ui.last_plugin_document.expect("line edit published");
    assert_eq!(after.0, app.tabs[app.active_tab].id);
    assert_ne!(after, before);
    assert_eq!(after.1, app.tabs[app.active_tab].scene.epochs.geometry_epoch);
    app.automation_op(r#"{"op":"query","type":"Line"}"#);
    assert_eq!(app.plugin_ui.last_plugin_document, Some(after));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn plugin_edit_publication_is_not_repeated_at_message_boundary() {
    use document::EntityType;
    use document::entities::Point;

    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    let mut host = super::super::super::plugin_host::HostSession::new(&mut app, tab);
    host.add_entity(EntityType::Point(Point::new()));
    let published = app.plugin_ui.last_plugin_document.expect("plugin write published");
    app.notify_plugins_document_changed();
    assert_eq!(app.plugin_ui.last_plugin_document, Some(published));
}

// ── Native-plugin notification dispatch (API v9) ─────────────────────
//
// The app-level tests observe the dispatch seam in
// `plugin::v4_support`: one recorded entry stands for one broadcast to
// every loaded native plugin, so counts here are counts per plugin. The
// write-semantics rule under test: dispatch happens at the message
// boundary — after the mutation settled, never mid-undo/mid-pick — so
// handlers may write through the plugin host API, and the fingerprint
// guards plus idempotent re-marks keep that loop finite.

fn plugin_dispatch_log() -> Vec<String> {
    crate::plugin::v4_support::take_test_dispatch_log()
}

// ── Plugin-panel surface facade (api v29, S08) ───────────────────────
//
// The MCP facade must produce the SAME event the GUI gesture produces:
// both routes run through the one PanelEventRouter and the one
// owner-targeted delivery, and the recorded dispatch log proves it.

fn register_widget_panel(app: &mut super::super::OpenCADStudio, panel_id: &str) {
    // The reaper keeps surfaces only for VISIBLE owners; an in-process
    // test sink makes "acme.widgetpack" visible without a process.
    crate::plugin::grip_points::install_in_process_sink("acme.widgetpack", |_host, _event| {
        ocs_plugin_api::host::CustomGripResponse::default()
    });
    let panel = ocs_plugin_api::dialog::PanelDef::new(panel_id, "Tree");
    let mut state = crate::ui::window::plugin_panel::PluginPanelState::from_def(panel);
    state.owner_plugin_id = Some("acme.widgetpack".into());
    app.plugin_panels.insert(panel_id.to_string(), state);
    let mut surface =
        ocs_plugin_api::widget::WidgetSurface::new(ocs_plugin_api::widget::WidgetRevision(1));
    surface.rows.insert(
        ocs_plugin_api::scene::StableId(7),
        ocs_plugin_api::widget::WidgetRow {
            label: "Run".to_owned(),
            children: ocs_plugin_api::widget::WidgetChildren::Leaf,
            action: Some("run".to_owned()),
        },
    );
    surface.roots = vec![ocs_plugin_api::scene::StableId(7)];
    app.panel_surfaces
        .publish_widget("acme.widgetpack", panel_id, surface)
        .expect("widget surface publishes");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn mcp_panel_action_routes_the_same_event_as_the_gui_gesture() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    register_widget_panel(&mut app, "acme:tree");

    // GUI path: the message the native widget renderer sends on
    // activation (button row = the user pressed the button). Drain the
    // log first: setup dispatches (new drawing etc.) must not count.
    let _ = plugin_dispatch_log();
    let _ = app.update(crate::app::Message::PluginPanel(crate::ui::window::plugin_panel::PluginPanelMsg::WidgetNodeActivated {
        owner: "acme.widgetpack".into(),
        panel: "acme:tree".into(),
        node: ocs_plugin_api::scene::StableId(7),
    }));
    let gui_log = plugin_dispatch_log();
    assert_eq!(
        gui_log.len(),
        1,
        "GUI activation dispatches exactly one event"
    );

    // MCP path: the SAME activation through the facade.
    let result = app.automation_op(
        r#"{"op":"plugin_panel_action","panel_id":"acme:tree","element":7,"kind":"node_activated"}"#,
    );
    assert_eq!(result["ok"], true, "facade result: {result}");
    let mcp_log = plugin_dispatch_log();
    assert_eq!(
        mcp_log.len(),
        1,
        "facade activation dispatches exactly one event"
    );

    // Equivalence: same panel + same event; the per-surface sequence
    // advanced by exactly one (identity is the sequence, not content).
    let gui = gui_log[0].clone();
    let mcp = mcp_log[0].clone();
    assert!(
        gui.starts_with("PanelSurfaceEvent(acme:tree, seq 1, "),
        "gui: {gui}"
    );
    assert!(
        mcp.starts_with("PanelSurfaceEvent(acme:tree, seq 2, "),
        "mcp: {mcp}"
    );
    let event_part = |entry: &str| {
        let (_seq, event) = entry
            .split_once(", seq ")
            .map(|(_, rest)| rest.split_once(", ").unwrap_or((rest, "")))
            .expect("seq split");
        event.to_string()
    };
    assert_eq!(
        event_part(&mcp),
        event_part(&gui),
        "identical event payloads"
    );
    assert_eq!(result["sequence"], 2);
    assert_eq!(result["kind"], "node_activated");
}

/// #5940: a client can wait until the plugins have drawn.
#[test]
fn plugin_wait_ends_when_no_plugin_asks_anything() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    let waited = app.automation_op(r#"{"op":"plugin_wait","quiet_ms":0}"#);
    assert_eq!((&waited["ok"], &waited["settled"]), (&true.into(), &true.into()), "{waited}");
    let refused = app.automation_op(r#"{"op":"plugin_wait","timeout_ms":-1}"#);
    assert_eq!(refused["ok"], false, "{refused}");
}

/// API v47: the bridge lists the host's operation registry, the catalog a
/// plugin reads with the op `ops.catalog@1` through the same registry,
/// with the kind-catalog fingerprint (S03a).
#[test]
fn plugin_ops_lists_the_host_operation_catalog() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let listed = app.automation_op(r#"{"op":"plugin_ops"}"#);
    assert_eq!(listed["ok"], true);
    let ops = listed["ops"].as_array().expect("ops is a list");
    let ids: Vec<&str> = ops.iter().filter_map(|op| op["op_id"].as_str()).collect();
    assert_eq!(
        ids,
        vec![
            ocs_plugin_api::OP_CATALOG,
            ocs_plugin_api::ops::OP_DESCRIBE,
            ocs_plugin_api::ops::OP_GET,
            ocs_plugin_api::ops::OP_PAGE,
            ocs_plugin_api::ops::OP_RESOLVE,
            ocs_plugin_api::ops::OP_AGGREGATE,
            ocs_plugin_api::ops::OP_DEPENDENTS,
            // S03d: the kind listing joins the reads.
            ocs_plugin_api::ops::OP_LIST,
            // v82: the boundary of a solid.
            ocs_plugin_api::ops::OP_SOLID_BOUNDARY,
            // S05a: the create op joins the registry as its first
            // mutating entry.
            ocs_plugin_api::ops::OP_CREATE,
            // S05b: the change and delete ops follow it.
            ocs_plugin_api::ops::OP_UPDATE,
            ocs_plugin_api::ops::OP_DELETE,
            // S07: the plugin's own command read, then the S03d
            // read-grant control, then the S09 provisional preview ops
            // and the v89 graphics ops.
            ocs_plugin_api::ops::OP_COMMANDS,
            ocs_plugin_api::ops::OP_READ_GRANT,
            ocs_plugin_api::ops::OP_STAGE,
            ocs_plugin_api::ops::OP_STAGE_DISCARD,
            ocs_plugin_api::ops::OP_GRAPHICS_SET,
            ocs_plugin_api::ops::OP_GRAPHICS_CLEAR,
            // v90: the drawing in the contract's own types.
            ocs_plugin_api::drawing::OP_DRAWING_READ,
            ocs_plugin_api::drawing::OP_DRAWING_LAYERS,
            ocs_plugin_api::drawing::OP_DRAWING_WRITE,
            // v91: its records.
            ocs_plugin_api::drawing::OP_DRAWING_RECORDS,
            // v104: the last whole-object edits, and a plugin's word that
            // it is done.
            ocs_plugin_api::drawing::OP_DRAWING_EDITS,
            ocs_plugin_api::drawing::OP_DRAWING_DRAWN,
            // v112: what a plugin says of objects while the drawing is open.
            ocs_plugin_api::drawing::OP_DRAWING_MARKS,
        ]
    );
    assert_eq!(ops[0]["effect"], "Read");
    let listed_op = |id: &str| ops.iter().find(|op| op["op_id"] == id).expect("listed above");
    let delete = listed_op(ocs_plugin_api::ops::OP_DELETE);
    assert_eq!(delete["effect"], "Mutate");
    let commands = listed_op(ocs_plugin_api::ops::OP_COMMANDS);
    assert_eq!(commands["effect"], "Read");
    let grant = listed_op(ocs_plugin_api::ops::OP_READ_GRANT);
    assert_eq!(grant["effect"], "Control");
    assert_eq!(grant["max_rows_examined"], serde_json::Value::Null);
    let stage = listed_op(ocs_plugin_api::ops::OP_STAGE_DISCARD);
    assert_eq!(stage["effect"], "Stage");
    let stage = listed_op(ocs_plugin_api::ops::OP_STAGE);
    assert_eq!(stage["effect"], "Stage");
    assert_eq!(stage["max_rows_examined"], serde_json::Value::Null);
    assert_eq!(ops[0]["max_items"], ocs_plugin_api::MAX_OP_ITEMS as u64);
    assert!(listed["catalog_fingerprint"]
        .as_str()
        .is_some_and(|fingerprint| fingerprint.starts_with("fnv1a64-")));
    // The read-grant maxima the catalog advertises.
    assert_eq!(
        listed["read_grant"]["max_rows"],
        ocs_plugin_api::ops::READ_GRANT_MAX_ROWS
    );
    assert_eq!(
        listed["read_grant"]["max_bytes"],
        ocs_plugin_api::ops::READ_GRANT_MAX_BYTES
    );
    assert_eq!(
        listed["read_grant"]["max_window_ms"],
        ocs_plugin_api::ops::READ_GRANT_MAX_WINDOW_MS
    );
}

#[test]
fn plugin_panels_overview_and_paged_rows_stay_bounded() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    register_widget_panel(&mut app, "acme:tree");

    let overview = app.automation_op(r#"{"op":"plugin_panels"}"#);
    assert_eq!(overview["ok"], true);
    assert_eq!(overview["panels"][0]["panel_id"], "acme:tree");
    assert_eq!(overview["panels"][0]["owner"], "acme.widgetpack");
    assert_eq!(overview["panels"][0]["tiers"]["widgets"]["rows"], 1);

    let detail =
        app.automation_op(r#"{"op":"plugin_panels","panel_id":"acme:tree","tier":"widgets"}"#);
    assert_eq!(detail["ok"], true);
    assert_eq!(detail["rows"][0]["id"], 7);
    assert_eq!(detail["rows"][0]["action"], "run");
    assert_eq!(detail["rows"][0]["children"], "leaf");
    assert!(detail["next"].is_null(), "single row has no next cursor");

    // Unknown elements/panels refuse without dispatching any SURFACE
    // event (the automation wrapper's post-op document notifications
    // are the ordinary broadcast law, not the surface tier).
    let surface_events = |log: &[String]| {
        log.iter()
            .filter(|e| e.starts_with("PanelSurfaceEvent"))
            .count()
    };
    let before = surface_events(&plugin_dispatch_log());
    let missing = app
        .automation_op(r#"{"op":"plugin_panel_action","panel_id":"acme:tree","element":99}"#);
    assert_eq!(missing["ok"], false);
    let unknown = app
        .automation_op(r#"{"op":"plugin_panel_action","panel_id":"nobody:here","element":7}"#);
    assert_eq!(unknown["ok"], false);
    assert_eq!(
        surface_events(&plugin_dispatch_log()),
        before,
        "refusals dispatch no surface events"
    );
}

#[test]
fn plugin_panels_pages_a_10k_row_surface_without_materializing_it() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    // Same visibility law as the helper: an in-process test sink keeps
    // the owner's surface alive across the pump's reaper sweep.
    crate::plugin::grip_points::install_in_process_sink("acme.widgetpack", |_host, _event| {
        ocs_plugin_api::host::CustomGripResponse::default()
    });
    let panel = ocs_plugin_api::dialog::PanelDef::new("acme:big", "Big");
    let mut state = crate::ui::window::plugin_panel::PluginPanelState::from_def(panel);
    state.owner_plugin_id = Some("acme.widgetpack".into());
    app.plugin_panels.insert("acme:big".into(), state);
    let mut surface =
        ocs_plugin_api::widget::WidgetSurface::new(ocs_plugin_api::widget::WidgetRevision(1));
    for id in 1..=10_000u64 {
        surface.rows.insert(
            ocs_plugin_api::scene::StableId(id),
            ocs_plugin_api::widget::WidgetRow {
                label: format!("row {id}"),
                children: ocs_plugin_api::widget::WidgetChildren::Leaf,
                action: None,
            },
        );
    }
    surface.roots = (1..=10_000u64)
        .map(ocs_plugin_api::scene::StableId)
        .collect();
    app.panel_surfaces
        .publish_widget("acme.widgetpack", "acme:big", surface)
        .expect("10k-row surface publishes (at the budget cap)");

    let detail = app.automation_op(
        r#"{"op":"plugin_panels","panel_id":"acme:big","tier":"widgets","rows":200}"#,
    );
    assert_eq!(detail["total_rows"], 10_000);
    assert_eq!(detail["rows"].as_array().map(Vec::len), Some(200));

    // Walk the cursor to the end: 50 pages of 200, ids strictly
    // increasing, every row seen exactly once.
    let mut seen = Vec::new();
    let mut after: Option<u64> = None;
    for _ in 0..1_000 {
        let mut request = json!({
            "op":"plugin_panels",
            "panel_id":"acme:big",
            "tier":"widgets",
            "rows":200,
        });
        if let Some(after) = after {
            request["after"] = json!(after);
        }
        let page = app.automation_op(&request.to_string());
        assert_eq!(page["ok"], true);
        let rows = page["rows"].as_array().cloned().unwrap_or_default();
        let empty = rows.is_empty();
        for row in &rows {
            seen.push(row["id"].as_u64().expect("row id"));
        }
        match page["next"]["after"].as_u64() {
            Some(next) => after = Some(next),
            None => break,
        }
        if empty {
            panic!("empty page with a next cursor");
        }
    }
    assert_eq!(seen.len(), 10_000, "every row paged exactly once");
    let mut sorted = seen.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, seen, "pages are strictly increasing");
    assert_eq!(seen.first(), Some(&1));
    assert_eq!(seen.last(), Some(&10_000));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_edit_dispatches_document_changed_once_per_epoch() {
    use document::EntityType;
    use document::entities::Point;

    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = plugin_dispatch_log();
    let tab = app.active_tab;

    let mut host = super::super::super::plugin_host::HostSession::new(&mut app, tab);
    host.add_entity(EntityType::Point(Point::new()));
    drop(host);
    app.notify_plugins_document_changed();

    let epoch = app.tabs[tab].scene.epochs.geometry_epoch;
    let log = plugin_dispatch_log();
    let changed: Vec<_> = log
        .iter()
        .filter(|entry| *entry == &format!("DocumentChanged({epoch})"))
        .collect();
    assert_eq!(
        changed.len(),
        1,
        "one settled edit dispatches exactly one DocumentChanged per plugin: {log:?}"
    );

    // The same epoch at the next boundary dispatches nothing further.
    app.notify_plugins_document_changed();
    let log = plugin_dispatch_log();
    assert!(
        log.iter()
            .all(|entry| *entry != format!("DocumentChanged({epoch})")),
        "the fingerprint guard suppresses duplicate dispatches: {log:?}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_selection_change_dispatches_selection_changed() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let _ = plugin_dispatch_log();
    let i = app.active_tab;

    let handle = app.tabs[i]
        .scene
        .session.document
        .entities()
        .next()
        .expect("the drawn line")
        .common()
        .handle;
    let selection: rustc_hash::FxHashSet<document::Handle> = std::iter::once(handle).collect();
    app.tabs[i].scene.replace_selection(selection);
    app.notify_plugins_selection_changed();

    let log = plugin_dispatch_log();
    assert!(
        log.contains(&"SelectionChanged(1 handles)".to_string()),
        "a real selection change dispatches SelectionChanged: {log:?}"
    );

    // Unchanged selection at the next boundary: nothing further.
    app.notify_plugins_selection_changed();
    let log = plugin_dispatch_log();
    assert_eq!(log.len(), 0, "no duplicate dispatch: {log:?}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_document_open_dispatches_document_opened_once() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    let _ = plugin_dispatch_log();

    app.automation_op(r#"{"op":"new"}"#);
    let tab_id = app.tabs[app.active_tab].id;
    let log = plugin_dispatch_log();
    let opened: Vec<_> = log
        .iter()
        .filter(|entry| **entry == format!("DocumentOpened({tab_id})"))
        .collect();
    assert_eq!(
        opened.len(),
        1,
        "a new document announces exactly one open: {log:?}"
    );

    // A follow-up op does not repeat it: the tab's pending flag cleared.
    app.automation_op(r#"{"op":"query","type":"Line"}"#);
    let log = plugin_dispatch_log();
    assert!(
        log.iter()
            .all(|entry| *entry != format!("DocumentOpened({tab_id})")),
        "no duplicate open dispatch: {log:?}"
    );
}

/// API v65: a tab switch is announced at the message boundary that notices
/// it, once for the tab that came in front, and not again while it stays
/// in front.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn switching_the_tab_announces_the_tab_in_front_once() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    let _ = plugin_dispatch_log();
    // The first drawing opened is in front: the boundary announces it.
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.tabs[app.active_tab].id;
    let log = plugin_dispatch_log();
    assert!(
        log.contains(&format!("TabActivated({tab})")),
        "the tab in front is announced: {log:?}"
    );
    // Staying in front is no change.
    app.notify_plugins_document_changed();
    let log = plugin_dispatch_log();
    assert!(
        log.iter().all(|entry| !entry.starts_with("TabActivated")),
        "no second announcement of the same tab: {log:?}"
    );
    // Another drawing was in front (another tab of this kind of drawing
    // would carry the next id); the one before is in front again.
    app.plugin_ui.last_plugin_tab_in_front = Some(tab + 1);
    app.notify_plugins_document_changed();
    let log = plugin_dispatch_log();
    let announced: Vec<_> = log
        .iter()
        .filter(|entry| **entry == format!("TabActivated({tab})"))
        .collect();
    assert_eq!(announced.len(), 1, "the tab in front is announced again: {log:?}");
}

/// API v111: turning a layer off changes no object, so the plugins hear of
/// it by itself, once.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_layer_turned_off_is_told_once() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.notify_plugins_document_changed();
    let told = |app: &mut super::super::OpenCADStudio| {
        app.notify_plugins_document_changed();
        plugin_dispatch_log().iter().filter(|entry| entry.starts_with("LayersChanged")).count()
    };
    assert_eq!(told(&mut app), 0);
    for command in ["-LAYER N WALLS ", "-LAYER OFF WALLS ", "-LAYER F WALLS ", "-LAYER LO WALLS ", "UNDO 1", "LAYOUT S Layout1", "LAYOUT S Model"] {
        let task = app.run_command_line(command);
        app.drive_headless_task(task).unwrap();
        assert_eq!((told(&mut app), told(&mut app)), (1, 0), "{command}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_file_open_dispatches_document_opened_through_the_message_flow() {
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let path =
        std::env::temp_dir().join(format!("ocs_opened_dispatch_{}.dxf", std::process::id(),));
    crate::io::save(&app.tabs[app.active_tab].scene.session.document, &path)
        .expect("save the open fixture");

    app.file_jobs.opening = Some(crate::app::OpenProgress {
        id: 7,
        name: "ocs_opened_dispatch.dxf".to_string(),
        source_path: Some(path.clone()),
        size_bytes: 0,
        state: std::sync::Arc::new(crate::io::OpenProgressState::new(
            crate::app::OPEN_PHASE_CACHING,
        )),
        started: std::time::Instant::now(),
        recovery_error: None,
        recovery_read_stats: None,
        fingerprint: None,
    });
    let bytes = std::fs::read(&path).expect("read the fixture back");
    let document = crate::io::load_bytes_finalized(&path, bytes).expect("reparse the fixture");
    let caches = crate::scene::build_derived_caches_with_progress(&document, &|_| {}, None);
    let _ = plugin_dispatch_log();
    let _ = app.update(crate::app::Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileOpened(
        7,
        Ok(Box::new((
            "ocs_opened_dispatch.dxf".to_string(),
            path.clone(),
            document,
            caches,
            None,
        ))),
    )));

    let tab_id = app.tabs[app.active_tab].id;
    let log = plugin_dispatch_log();
    let opened: Vec<_> = log
        .iter()
        .filter(|entry| **entry == format!("DocumentOpened({tab_id})"))
        .collect();
    assert_eq!(
        opened.len(),
        1,
        "the file-open message announces exactly one open: {log:?}"
    );
    // The next message boundary does not repeat it.
    app.notify_plugins_document_opened();
    let log = plugin_dispatch_log();
    assert_eq!(log.len(), 0, "the pending flag dedupes: {log:?}");
    let _ = std::fs::remove_file(&path);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn idempotent_designation_remarks_cannot_loop_the_dispatch() {
    use document::EntityType;
    use document::entities::Point;

    // Models the consumer plugin's re-mark handler: on DocumentChanged it
    // re-marks its entities through the plugin host API. The write goes
    // through, but because a re-mark of already-designated geometry is a
    // documented no-op — no epoch bump, no undo step, no publish — the
    // notification loop terminates instead of feeding itself.
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = plugin_dispatch_log();
    let tab = app.active_tab;

    let mut host = super::super::super::plugin_host::HostSession::new(&mut app, tab);
    let handle = host.add_entity(EntityType::Point(Point::new()));
    host.set_reference_only(handle, true).expect("mark");
    // The handler's "write": an idempotent re-mark after the notification.
    host.set_reference_only(handle, true)
        .expect("idempotent re-mark");
    drop(host);
    assert!(app.tabs[tab].scene.session.is_reference_only(handle));

    app.notify_plugins_document_changed();
    let epoch = app.tabs[tab].scene.epochs.geometry_epoch;
    let log = plugin_dispatch_log();
    let changed: Vec<_> = log
        .iter()
        .filter(|entry| **entry == format!("DocumentChanged({epoch})"))
        .collect();
    assert_eq!(
        changed.len(),
        1,
        "the designation write dispatched once, not one per re-mark: {log:?}"
    );

    // A further boundary run finds the same epoch: the loop has ended.
    app.notify_plugins_document_changed();
    let log = plugin_dispatch_log();
    assert_eq!(log.len(), 0, "idempotent re-marks emit nothing: {log:?}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn history_replay_emits_no_plugin_notifications_itself() {
    use document::EntityType;
    use document::entities::Point;

    // Undo/redo replay never publishes: the notification boundary is the
    // only channel, so replaying history steps in isolation is silent.
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = plugin_dispatch_log();
    let tab = app.active_tab;

    let mut host = super::super::super::plugin_host::HostSession::new(&mut app, tab);
    let handle = host.add_entity(EntityType::Point(Point::new()));
    host.set_reference_only(handle, true).expect("mark");
    drop(host);

    let _ = plugin_dispatch_log();
    app.undo_steps(1);
    assert!(
        !app.tabs[tab].scene.session.is_reference_only(handle),
        "undo reverted the designation"
    );
    let log = plugin_dispatch_log();
    assert_eq!(
        log.len(),
        0,
        "history replay itself emits no plugin notifications: {log:?}"
    );

    app.redo_steps(1);
    assert!(app.tabs[tab].scene.session.is_reference_only(handle));
    let log = plugin_dispatch_log();
    assert_eq!(log.len(), 0, "redo replay is equally silent: {log:?}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dispatching_without_loaded_plugins_leaves_the_app_state_untouched() {
    // The default `on_notification` is a no-op; with no plugin processes
    // loaded, a full boundary pass must not disturb the host.
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let epoch = app.tabs[i].scene.epochs.geometry_epoch;
    let selected: Vec<document::Handle> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();

    let _ = plugin_dispatch_log();
    app.notify_plugins_selection_changed();
    app.notify_plugins_document_changed();
    app.notify_plugins_document_opened();
    let log = plugin_dispatch_log();

    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, epoch);
    assert_eq!(
        app.tabs[i]
            .scene
            .session.selection_set.selected
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        selected
    );
    assert!(
        log.iter().all(|entry| !entry.starts_with("DocumentOpened")),
        "a start-tab-free app does not announce spurious opens: {log:?}"
    );
}
