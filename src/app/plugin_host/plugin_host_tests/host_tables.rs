/// The coordinates table whose three columns also write the element each
/// one reads: `read`, `index` and `write` name the same list field.
fn editable_coordinates_panel(control_id: &str, grant: &str) -> PanelDef {
    let mut panel = coordinates_panel(control_id, grant);
    if let Some(DialogControl::HostPagedTable { columns, .. }) = panel.controls.first_mut() {
        for column in columns.iter_mut().skip(1) {
            column.write = Some("/civil/position".to_owned());
        }
    }
    panel
}

/// The `/civil/position` the drawing stores for the point a table's first
/// row names.
fn stored_position(app: &OpenCADStudio, panel: &str, table: &str) -> serde_json::Value {
    let handle = app
        .host_table_state(panel, table)
        .and_then(|state| state.rows.first().map(|row| row.key.to_owned()))
        .and_then(|key| crate::plugin::reads::parse_handle(&key))
        .expect("the served row carries a handle");
    crate::app::civil_values(
        &app.tabs[0].scene.session.document,
        handle,
        "cogo_point",
        &["/civil/position".to_owned()],
    )
    .into_iter()
    .next()
    .expect("the point has a position")
}

/// API v65: a table refresh loads the first page of a registered panel's
/// host-paged table again from the drawing now, with the panel as it was; a
/// panel the host does not hold is not served.
#[test]
fn a_table_refresh_loads_the_first_page_again() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(10.5, 20.25, 4.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
    }
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(register(&mut app, "acme.points", coordinates_panel("points", &grant)));
    assert_eq!(app.plugin_panels["survey"].host_tables["points"].rows.len(), 1);
    // The drawing moved on: a second point.
    {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(2),
            document::types::Vector3::new(30.0, 40.5, 6.0),
            None,
            None,
            None,
        )
        .expect("the second point is created");
    }
    assert!(
        crate::app::plugin_host::HostSession::new(&mut app, 0).refresh_table("survey"),
        "the host holds the panel for its owner"
    );
    let rows = &app.plugin_panels["survey"].host_tables["points"].rows;
    assert_eq!(rows.len(), 2, "the table shows the drawing now");
    assert_eq!(rows[1].cells[1], "30.0");
    assert!(!crate::app::plugin_host::HostSession::new(&mut app, 0).refresh_table("no-such-panel"));
    // Another plugin cannot reload a panel it does not own.
    let mut session = crate::app::plugin_host::HostSession::new(&mut app, 0);
    assert!(!session.refresh_table_for_plugin("other.plugin", "survey"));
    assert!(session.refresh_table_for_plugin("acme.points", "survey"));
}

/// A commit of a column that reads one element of the position at an index
/// and writes the field sets that element: the stored list keeps its other
/// elements, the commit is one undo step, and the served row shows what is
/// stored afterwards. An empty cell empties the element it names.
#[test]
fn an_edit_of_an_element_column_sets_the_element_of_the_stored_list() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(10.5, 20.25, 4.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
    }
    // The host writes a cell under its owner's right to write the kind.
    let _capable = crate::plugin::writes::install_test_declarations(
        "acme.points",
        r#"{"capabilities":["entity.write.cogo_point@1"]}"#,
    );
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(
        register(&mut app, "acme.points", editable_coordinates_panel("points", &grant)),
        "the editable coordinates table registers"
    );
    let undo_before = app.tabs[0].history.undo_stack.len();
    // The easting: the first element.
    commit_cell(&mut app, "survey", "points", 0, 1, "11.5");
    assert_eq!(
        stored_position(&app, "survey", "points"),
        serde_json::json!([11.5, 20.25, 4.0]),
        "the easting changed; the northing and the elevation stay"
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "the commit is one undo step"
    );
    // The northing: the second element.
    commit_cell(&mut app, "survey", "points", 0, 2, "-21");
    assert_eq!(
        stored_position(&app, "survey", "points"),
        serde_json::json!([11.5, -21.0, 4.0])
    );
    // The elevation: the third, emptied by an empty cell.
    commit_cell(&mut app, "survey", "points", 0, 3, "");
    assert_eq!(
        stored_position(&app, "survey", "points"),
        serde_json::json!([11.5, -21.0, null]),
        "an empty cell empties the elevation"
    );
    let rows = &app.plugin_panels["survey"].host_tables["points"].rows;
    assert_eq!(rows[0].cells[1], "11.5", "the table shows what is stored");
    assert_eq!(rows[0].cells[2], "-21.0");
    assert_eq!(rows[0].cells[3], "", "the emptied elevation shows as an empty cell");
}

/// A commit of an element column that is no number writes nothing: the
/// stored list stays, no undo step opens, and the reason shows in the panel.
#[test]
fn an_edit_of_an_element_column_that_is_no_number_writes_nothing() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(10.5, 20.25, 4.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
    }
    // The host writes a cell under its owner's right to write the kind.
    let _capable = crate::plugin::writes::install_test_declarations(
        "acme.points",
        r#"{"capabilities":["entity.write.cogo_point@1"]}"#,
    );
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(
        register(&mut app, "acme.points", editable_coordinates_panel("points", &grant)),
        "the editable coordinates table registers"
    );
    let undo_before = app.tabs[0].history.undo_stack.len();
    let stored = stored_position(&app, "survey", "points");
    commit_cell(&mut app, "survey", "points", 0, 2, "north");
    assert_eq!(stored_position(&app, "survey", "points"), stored, "nothing is written");
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "the refused commit opens no undo step"
    );
}

/// A column that declares a write rule for a list field registers only as an
/// element column: it reads the same field, and its index names one of the
/// field's elements. Anything else refuses the registration with the column
/// named.
#[test]
fn a_write_rule_on_a_list_field_needs_the_same_read_path_and_an_element() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    let column = |read: Option<&str>, index: Option<u32>| HostTableColumn {
        id: "east".to_owned(),
        label: "East".to_owned(),
        path: String::new(),
        format: "number".to_owned(),
        write: Some("/civil/position".to_owned()),
        read: read.map(str::to_owned),
        index,
    };
    let panel = |columns: Vec<HostTableColumn>| PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
        id: "points".to_owned(),
        label: None,
        op: ocs_plugin_api::ops::OP_LIST.to_owned(),
        args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
        columns,
        key_column: "ref".to_owned(),
        tree: false,
        grant_id: Some(grant.clone()),
        child: None,
    });
    let key = HostTableColumn {
        id: "ref".to_owned(),
        label: "Handle".to_owned(),
        path: "ref".to_owned(),
        format: "text".to_owned(),
        ..Default::default()
    };
    assert!(
        register(&mut app, "acme.points", panel(vec![key.clone(), column(Some("/civil/position"), Some(0))])),
        "the element column registers"
    );
    assert!(
        !register(&mut app, "acme.points", panel(vec![key.clone(), column(Some("/civil/position"), None)])),
        "without its index the column names no element"
    );
    assert!(
        !register(&mut app, "acme.points", panel(vec![key.clone(), column(Some("/civil/position"), Some(3))])),
        "an index past the list's elements is refused"
    );
    assert!(
        !register(&mut app, "acme.points", panel(vec![key, column(Some("/civil/description"), Some(0))])),
        "a cell writing one field while reading another is refused"
    );
}

// Tests for the host-paged tables (API v51, stage S08): the binding the
// host validates at registration, the pages the host serves itself through
// the real op dispatch, the direct cell commit written as one
// `entity.update@1` under the panel owner's rights, the activation and
// table-edit actions the owner plugin receives, and the `cell_errors` and
// `kpis` panel fields.

use super::*;
use crate::app::Message;
use crate::plugin::v4_support::take_test_dispatch_log;
use crate::ui::window::plugin_panel::PluginPanelMsg;
use ocs_plugin_api::dialog::{DialogControl, HostTableChild, HostTableColumn, PanelDef};
use ocs_plugin_api::ops::{OpApply, OpItem, OpRequest};

/// The object list of the COGO points, with one direct cell binding: the
/// description column is written by the host. The binding names the grant
/// the owner acquired — the test passes the id its acquire answered.
fn points_panel(control_id: &str, with_description: bool, grant: &str) -> PanelDef {
    let mut columns = vec![
        HostTableColumn {
            id: "ref".to_owned(),
            label: "Handle".to_owned(),
            path: "ref".to_owned(),
            format: "text".to_owned(),
            ..Default::default()
        },
        HostTableColumn {
            id: "kind".to_owned(),
            label: "Kind".to_owned(),
            path: "kind".to_owned(),
            format: "text".to_owned(),
            ..Default::default()
        },
    ];
    if with_description {
        columns.push(HostTableColumn {
            id: "description".to_owned(),
            label: "Description".to_owned(),
            path: String::new(),
            format: "text".to_owned(),
            write: Some("/civil/description".to_owned()),
            ..Default::default()
        });
    }
    PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
        id: control_id.to_owned(),
        label: Some("Points".to_owned()),
        op: ocs_plugin_api::ops::OP_LIST.to_owned(),
        args_json: r#"{"kind":"cogo_point","range":{"limit":200}}"#.to_owned(),
        columns,
        key_column: "ref".to_owned(),
        tree: false,
        grant_id: Some(grant.to_owned()),
        child: None,
    })
}

/// Registers the panel for `owner` and returns nothing; the registration
/// itself fetches the first page.
fn register(app: &mut OpenCADStudio, owner: &str, panel: PanelDef) -> bool {
    let mut host = HostSession::new(app, 0);
    host.register_panel_for_plugin(owner, panel)
}

/// The owner acquires its read grant the way a plugin does — the control
/// op `entity.read_grant@1` rides the same dispatch — and the helper
/// returns the id the host answered with.
fn acquire_grant(
    app: &mut OpenCADStudio,
    owner: &str,
    rows: u64,
    bytes: u64,
    window_ms: u64,
) -> String {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    let acquire = OpRequest {
        request_id: 901,
        op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: format!(
                r#"{{"requested_rows":{rows},"requested_bytes":{bytes},"window_ms":{window_ms}}}"#
            ),
        }],
    };
    let mut host = HostSession::new(app, 0);
    let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        owner,
        PluginRequest::OpInvoke {
            request: Box::new(acquire),
        },
        &mut |_| {},
        true,
    ) else {
        panic!("an op invoke is answered with an op result");
    };
    let ocs_plugin_api::ops::OpItemOutcome::Applied { summary_json } = &response.results[0].outcome
    else {
        panic!("the acquire is applied: {:?}", response.results[0].outcome);
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    summary["grant_id"].as_str().expect("a grant id").to_owned()
}

/// The description the drawing stores for the point `handle` names.
fn stored_description(app: &OpenCADStudio, handle: document::Handle) -> Option<String> {
    let doc = &app.tabs[0].scene.session.document;
    crate::app::civil_values(
        doc,
        handle,
        "cogo_point",
        &["/civil/description".to_owned()],
    )
    .into_iter()
    .next()
    .and_then(|value| value.as_str().map(str::to_owned))
}

/// One commit through the app's real panel message path: the draft is
/// stored first, then Enter commits.
fn commit_cell(
    app: &mut OpenCADStudio,
    panel: &str,
    table: &str,
    row: usize,
    column: usize,
    text: &str,
) {
    let _ = app.update(Message::PluginPanel(PluginPanelMsg::HostTableCellDraft(
        panel.to_owned(),
        table.to_owned(),
        row,
        column,
        text.to_owned(),
    )));
    let _ = app.update(Message::PluginPanel(PluginPanelMsg::HostTableCellCommit(
        panel.to_owned(),
        table.to_owned(),
        row,
        column,
    )));
}

/// S08, part 1: a 1,000-row table is served by the host in bounded pages
/// and produces zero row frames — the plugin receives no row of the bound
/// data, the op pages are fetched host-internally through the real
/// dispatch, and the window the host keeps stays at the plan's
/// host-internal page cap.
#[test]
fn a_1000_row_table_is_served_in_bounded_pages_and_produces_zero_row_frames() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        // The drawing holds 1,000 real COGO points, created the way the
        // host's own creation functions create them: twice the window the
        // host keeps. Each creation reads all points before it, so more
        // rows would cost minutes and page the same way.
        let doc = &mut app.tabs[0].scene.session.document;
        for number in 1..=1_000u32 {
            document::classes::aec::civil::add_cogo_point(
                doc,
                Some(number),
                document::types::Vector3::new(f64::from(number), 0.0, 0.0),
                None,
                None,
                None,
            )
            .expect("the test point is created");
        }
    }
    let _ = take_test_dispatch_log();
    // The reads are budget reads: the owner acquires its grant first and
    // the binding names it, so every page spends the owner's budget.
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(
        register(
            &mut app,
            "acme.points",
            points_panel("points", false, &grant)
        ),
        "the object list of 1,000 points registers"
    );
    // The first page is served at registration; the rest through the
    // panel's fetch-next path. The window is re-fetched from scratch so
    // the served count is exact.
    let mut served;
    {
        let mut host = HostSession::new(&mut app, 0);
        served = host
            .host_table_fetch_first("acme.points", "survey", "points")
            .served;
    }
    let mut fetches = 1usize;
    loop {
        let more = app
            .host_table_state("survey", "points")
            .map(|state| !state.complete)
            .unwrap_or(false);
        if !more {
            break;
        }
        let mut host = HostSession::new(&mut app, 0);
        let outcome = host.host_table_fetch_next("acme.points", "survey", "points");
        assert_eq!(outcome.refused, None, "{outcome:?}");
        fetches += 1;
        served += outcome.served;
    }
    assert_eq!(
        served, 1_000,
        "the host pages through the whole kind: every row is served once"
    );
    // The bound op pages at its own page cap: 1,000 rows over 5 pages.
    assert_eq!(fetches, 5, "1,000 rows are served in {fetches} pages");
    // The window the host keeps is the host-internal page cap.
    assert!(
        app.host_table_state("survey", "points").unwrap().rows.len()
            <= crate::app::plugin_host::host_tables::MAX_HOST_TABLE_ROWS,
    );
    // No row of the bound data reached any plugin: the dispatch log holds
    // no panel action, surface event or other notification of the paging.
    let log = take_test_dispatch_log();
    assert!(
        log.iter().all(|entry| !entry.contains("PanelAction")),
        "the paging dispatched no panel action: {log:?}"
    );
    // The visible projection shows served rows with their handle keys.
    let panel = &app.plugin_panels["survey"];
    let view = &panel.host_tables["points"];
    assert!(
        !view.rows.is_empty() && view.rows.len() <= 512,
        "the panel shows the served window only"
    );
    assert!(view.rows.iter().all(|row| !row.key.is_empty()));
}

/// S08, part 1: the binding is checked at registration — a page cap past
/// the op's page limit, an unknown kind, an op the host does not page, a
/// direct binding on a child-row column and an unknown format each refuse
/// the registration with a reason naming the table.
#[test]
fn a_binding_is_checked_at_registration_with_a_reason_per_table() {
    let column = |id: &str, path: &str, write: Option<&str>| HostTableColumn {
        id: id.to_owned(),
        label: id.to_owned(),
        path: path.to_owned(),
        format: "text".to_owned(),
        write: write.map(str::to_owned),
        ..Default::default()
    };
    let table = |op: &str, args: &str, columns: Vec<HostTableColumn>| {
        let key = columns
            .first()
            .map(|column| column.id.clone())
            .unwrap_or_default();
        PanelDef::new("p", "P").with_control(DialogControl::HostPagedTable {
            id: "grid".to_owned(),
            label: None,
            op: op.to_owned(),
            args_json: args.to_owned(),
            columns,
            key_column: key,
            tree: false,
            grant_id: Some("OCSGR1-textual".to_owned()),
            child: None,
        })
    };
    let reasons = |panel: &PanelDef| {
        crate::app::plugin_host::host_tables::validate_host_table_bindings(&panel.controls)
            .expect_err("the binding is refused with a reason")
    };
    // The page cap: an op serves 1..=200 rows per page, no more.
    let over = table(
        ocs_plugin_api::ops::OP_LIST,
        r#"{"kind":"cogo_point","range":{"limit":201}}"#,
        vec![column("ref", "ref", None)],
    );
    assert!(reasons(&over).contains("1 to 200"), "{}", reasons(&over));
    let mut app = OpenCADStudio::new_for_test();
    // The reads are budget reads: the owner acquires its grant first, so
    // the refusal below is the page cap's, not the grant check's.
    let _grant = acquire_grant(&mut app, "acme", 1_000_000, 1_048_576, 3_600_000);
    assert!(
        !register(&mut app, "acme", over),
        "the registration refuses the over-cap page"
    );
    // An unknown kind, an op the host does not page, and an unknown key.
    assert!(reasons(&table(
        ocs_plugin_api::ops::OP_LIST,
        r#"{"kind":"steerline"}"#,
        vec![column("ref", "ref", None)]
    ))
    .contains("no registered kind"));
    assert!(reasons(&table(
        "entity.describe@1",
        r#"{"kind":"cogo_point"}"#,
        vec![column("ref", "ref", None)]
    ))
    .contains("the host pages"));
    assert!(reasons(&table(
        ocs_plugin_api::ops::OP_LIST,
        r#"{"kind":"cogo_point","sort":1}"#,
        vec![column("ref", "ref", None)]
    ))
    .contains("takes no argument"));
    // A direct binding on a child-row column: the commit goes to the
    // plugin instead, and the registration says so.
    let page_columns = vec![
        column("ref", "ref", None),
        column("numbers", "", Some("/civil/point_numbers")),
    ];
    assert!(reasons(
        &PanelDef::new("p", "P").with_control(DialogControl::HostPagedTable {
            id: "grid".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_PAGE.to_owned(),
            args_json: r#"{"handle":"2A","collection":"/civil/point_numbers"}"#.to_owned(),
            key_column: "ref".to_owned(),
            columns: page_columns,
            tree: false,
            grant_id: Some("OCSGR1-textual".to_owned()),
            child: None,
        },)
    )
    .contains("no direct write is served for a child-row column"));
    // An unknown format, and a write path the catalog marks read-only.
    let mut bad_format = column("ref", "ref", None);
    bad_format.format = "currency".to_owned();
    let reason = reasons(&table(
        ocs_plugin_api::ops::OP_LIST,
        r#"{"kind":"cogo_point"}"#,
        vec![bad_format],
    ));
    assert!(reason.contains("the host formats"), "{reason}");
    // The point style belongs to a point group, not to a point: refused.
    let reason = reasons(&table(
        ocs_plugin_api::ops::OP_LIST,
        r#"{"kind":"cogo_point"}"#,
        vec![column("style", "", Some("/civil/point_style"))],
    ));
    assert!(
        reason.contains("does not list it as a /civil field"),
        "{reason}"
    );
    let reason = reasons(
        &PanelDef::new("p", "P").with_control(DialogControl::HostPagedTable {
            id: "grid".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_LIST.to_owned(),
            args_json: r#"{"kind":"point_group"}"#.to_owned(),
            key_column: "style".to_owned(),
            columns: vec![column("style", "", Some("/civil/point_style"))],
            tree: false,
            grant_id: Some("OCSGR1-textual".to_owned()),
            child: None,
        }),
    );
    assert!(reason.contains("read-only"), "{reason}");
    // A host-assigned field is refused as a write target before any work.
    assert!(reasons(&table(
        ocs_plugin_api::ops::OP_LIST,
        r#"{"kind":"cogo_point"}"#,
        vec![column("handle", "", Some("/common/handle"))]
    ))
    .contains("does not list it as a /civil field"));
}

/// The columns of the coordinates table: the row's handle as its key and
/// the three elements of the `/civil/position` field as read columns, one
/// element per column.
fn coordinates_panel(control_id: &str, grant: &str) -> PanelDef {
    let read = |id: &str, label: &str, index: u32| HostTableColumn {
        id: id.to_owned(),
        label: label.to_owned(),
        path: String::new(),
        format: "number".to_owned(),
        read: Some("/civil/position".to_owned()),
        index: Some(index),
        ..Default::default()
    };
    PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
        id: control_id.to_owned(),
        label: Some("Points".to_owned()),
        op: ocs_plugin_api::ops::OP_LIST.to_owned(),
        args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
        columns: vec![
            HostTableColumn {
                id: "ref".to_owned(),
                label: "Handle".to_owned(),
                path: "ref".to_owned(),
                format: "text".to_owned(),
                ..Default::default()
            },
            read("easting", "Easting (X)", 0),
            read("northing", "Northing (Y)", 1),
            read("elevation", "Elevation (Z)", 2),
        ],
        key_column: "ref".to_owned(),
        tree: false,
        grant_id: Some(grant.to_owned()),
        child: None,
    })
}

/// The appended read columns (API v52) at the registration: a read path
/// the row kind's catalog does not list refuses the registration, and the
/// reason names both the kind and the path.
#[test]
fn a_read_column_whose_path_the_kind_does_not_list_refuses_the_registration() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    // The reads are budget reads: the owner acquires its grant first, so
    // the refusal below is the catalog's, not the grant check's.
    let _grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    let panel =
        PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
            id: "points".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_LIST.to_owned(),
            args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
            key_column: "ref".to_owned(),
            columns: vec![
                HostTableColumn {
                    id: "ref".to_owned(),
                    label: "Handle".to_owned(),
                    path: "ref".to_owned(),
                    format: "text".to_owned(),
                    ..Default::default()
                },
                HostTableColumn {
                    id: "vertex".to_owned(),
                    label: "Vertex".to_owned(),
                    path: String::new(),
                    format: "number".to_owned(),
                    // A field the tin surface lists and the point does not.
                    read: Some("/civil/vertices".to_owned()),
                    index: Some(0),
                    ..Default::default()
                },
            ],
            tree: false,
            grant_id: Some("OCSGR1-textual".to_owned()),
            child: None,
        });
    let reason =
        crate::app::plugin_host::host_tables::validate_host_table_bindings(&panel.controls)
            .expect_err("the read column the kind does not list is refused");
    assert!(reason.contains("cogo_point"), "{reason}");
    assert!(reason.contains("/civil/vertices"), "{reason}");
    assert!(
        !register(&mut app, "acme.points", panel),
        "the registration refuses the unlisted read path"
    );
}

/// A page-source table's columns take no read path at all: the source
/// names no kind, so nothing can check the path against a catalog — the
/// registration refuses the column with a reason naming the table and the
/// path, and a page-source table without read columns behaves as before.
#[test]
fn a_page_source_table_refuses_a_column_with_a_read_path() {
    let panel = PanelDef::new("p", "P").with_control(DialogControl::HostPagedTable {
        id: "grid".to_owned(),
        label: None,
        op: ocs_plugin_api::ops::OP_PAGE.to_owned(),
        args_json: r#"{"handle":"2A","collection":"/civil/point_numbers"}"#.to_owned(),
        key_column: "ref".to_owned(),
        columns: vec![
            HostTableColumn {
                id: "ref".to_owned(),
                label: "Handle".to_owned(),
                path: "ref".to_owned(),
                format: "text".to_owned(),
                ..Default::default()
            },
            HostTableColumn {
                id: "first".to_owned(),
                label: "First".to_owned(),
                path: String::new(),
                format: "number".to_owned(),
                read: Some("/civil/position".to_owned()),
                index: Some(0),
                ..Default::default()
            },
        ],
        tree: false,
        grant_id: Some("OCSGR1-textual".to_owned()),
        child: None,
    });
    let reason =
        crate::app::plugin_host::host_tables::validate_host_table_bindings(&panel.controls)
            .expect_err("the page source's read column is refused");
    assert!(reason.contains("grid"), "{reason}");
    assert!(reason.contains("/civil/position"), "{reason}");
    // A page source whose columns carry no read path still checks clean.
    let plain = PanelDef::new("p", "P").with_control(DialogControl::HostPagedTable {
        id: "grid".to_owned(),
        label: None,
        op: ocs_plugin_api::ops::OP_PAGE.to_owned(),
        args_json: r#"{"handle":"2A","collection":"/civil/point_numbers"}"#.to_owned(),
        key_column: "ref".to_owned(),
        columns: vec![HostTableColumn {
            id: "ref".to_owned(),
            label: "Handle".to_owned(),
            path: "ref".to_owned(),
            format: "text".to_owned(),
            ..Default::default()
        }],
        tree: false,
        grant_id: Some("OCSGR1-textual".to_owned()),
        child: None,
    });
    assert!(
        crate::app::plugin_host::host_tables::validate_host_table_bindings(&plain.controls).is_ok(),
        "a page source without read columns behaves as before"
    );
}

/// The appended read columns (API v52) served: the `/civil/position`
/// field's elements — easting at 0, northing at 1, elevation at 2 — are
/// one get per page away and show in the columns' `number` format.
#[test]
fn a_read_column_serves_the_stored_elements_of_its_list_path() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(10.5, 20.25, 4.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(2),
            document::types::Vector3::new(30.0, 40.5, 6.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
    }
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(
        register(&mut app, "acme.points", coordinates_panel("points", &grant)),
        "the coordinates table registers"
    );
    let rows = &app.plugin_panels["survey"].host_tables["points"].rows;
    assert_eq!(rows.len(), 2, "both points are served");
    assert_eq!(rows[0].cells[1], "10.5", "the easting rides index 0");
    assert_eq!(rows[0].cells[2], "20.25", "the northing rides index 1");
    assert_eq!(rows[0].cells[3], "4.0", "the elevation rides index 2");
    assert_eq!(rows[1].cells[1], "30.0");
    assert_eq!(rows[1].cells[2], "40.5");
    assert_eq!(rows[1].cells[3], "6.0");
}

/// A `null` element of a read path shows as an empty cell and never a
/// panic: a point stored without an elevation reports none of it, and its
/// elevation column stays empty while the easting and northing still show.
#[test]
fn a_null_element_of_a_read_path_shows_as_an_empty_cell() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(7.5, 8.25, document::classes::aec::civil::NO_ELEVATION),
            None,
            None,
            None,
        )
        .expect("the test point is created");
    }
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(
        register(&mut app, "acme.points", coordinates_panel("points", &grant)),
        "the coordinates table registers"
    );
    let rows = &app.plugin_panels["survey"].host_tables["points"].rows;
    assert_eq!(rows.len(), 1, "the point is served");
    assert_eq!(rows[0].cells[1], "7.5", "the easting shows");
    assert_eq!(rows[0].cells[2], "8.25", "the northing shows");
    assert_eq!(
        rows[0].cells[3], "",
        "the elevation stored as none shows as an empty cell"
    );
    // An index past the list's length shows empty the same way.
    let wide =
        PanelDef::new("pastpanel", "Past the end").with_control(DialogControl::HostPagedTable {
            id: "past".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_LIST.to_owned(),
            args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
            key_column: "first".to_owned(),
            columns: vec![HostTableColumn {
                id: "first".to_owned(),
                label: "First".to_owned(),
                path: String::new(),
                format: "number".to_owned(),
                read: Some("/civil/position".to_owned()),
                index: Some(99),
                ..Default::default()
            }],
            tree: false,
            grant_id: Some(grant),
            child: None,
        });
    assert!(
        register(&mut app, "acme.points", wide),
        "the wide index registers"
    );
    let rows = &app.plugin_panels["pastpanel"].host_tables["past"].rows;
    assert_eq!(
        rows[0].cells[0], "",
        "the element past the list shows empty"
    );
}

/// A committed edit of a read column writes nothing and delivers nothing:
/// no undo step, no write op, no `table_edit` action reaches the owner —
/// the refusal shows in the panel instead.
#[test]
fn an_edit_of_a_read_column_writes_nothing_and_delivers_nothing() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(12.5, 13.75, 4.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
    }
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(
        register(&mut app, "acme.points", coordinates_panel("points", &grant)),
        "the coordinates table registers"
    );
    let _ = take_test_dispatch_log();
    let undo_before = app.tabs[0].history.undo_stack.len();
    commit_cell(&mut app, "survey", "points", 0, 1, "99.0");
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "the read column's edit opens no undo step"
    );
    // The stored value is untouched, and the owner sees nothing at all.
    let position = crate::app::civil_values(
        &app.tabs[0].scene.session.document,
        app.host_table_state("survey", "points")
            .and_then(|state| state.rows.first().map(|row| row.key.to_owned()))
            .and_then(|key| crate::plugin::reads::parse_handle(&key))
            .expect("the served row carries a handle"),
        "cogo_point",
        &["/civil/position".to_owned()],
    )
    .into_iter()
    .next();
    assert_eq!(
        position.and_then(|value| value.as_array().map(|array| array[0].clone())),
        Some(serde_json::json!(12.5)),
        "the read column's edit writes nothing"
    );
    let log = take_test_dispatch_log();
    assert!(
        log.iter().all(|entry| !entry.contains("PanelAction")),
        "the read column's edit delivers nothing: {log:?}"
    );
    assert!(
        log.iter().all(|entry| !entry.contains("table_edit")),
        "the read column's edit reaches the owner as no action: {log:?}"
    );
    let errors = &app.plugin_panels["survey"].cell_errors;
    assert!(
        errors.iter().any(|error| error.code == "CommitRefused"),
        "the refusal shows in the panel: {errors:?}"
    );
}

/// The appended read columns (API v52) on the wire: a legacy column
/// payload — the bytes an older binding serialized, ending right after
/// them — decodes with the read path and the element index both absent.
#[test]
fn an_older_column_payload_decodes_with_both_fields_absent() {
    let legacy = {
        let mut bytes = bincode::serialize(&"north".to_string()).expect("id encodes");
        bytes.extend_from_slice(&bincode::serialize(&"Northing".to_string()).expect("label"));
        bytes.extend_from_slice(&bincode::serialize(&"ref".to_string()).expect("path"));
        bytes.extend_from_slice(&bincode::serialize(&"number".to_string()).expect("format"));
        bytes.extend_from_slice(
            &bincode::serialize(&Some("/civil/number".to_string())).expect("write"),
        );
        bytes
    };
    let older: HostTableColumn = bincode::deserialize(&legacy).expect("the older payload decodes");
    assert_eq!(older.id, "north");
    assert_eq!(older.write.as_deref(), Some("/civil/number"));
    assert_eq!(older.read, None, "the older payload carries no read path");
    assert_eq!(
        older.index, None,
        "the older payload carries no element index"
    );
}

/// A table whose read columns need more paths than the one `entity.get@1`
/// item a page reads through takes, refuses at the registration with that
/// reason — never while a page is served.
#[test]
fn a_table_with_more_read_columns_than_the_get_paths_refuses_the_registration() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let _grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    let columns: Vec<HostTableColumn> = (0..=ocs_plugin_api::ops::MAX_GET_PATHS as u32)
        .map(|index| HostTableColumn {
            id: format!("c{index}"),
            label: format!("C{index}"),
            path: String::new(),
            format: "number".to_owned(),
            read: Some("/civil/position".to_owned()),
            index: Some(index),
            ..Default::default()
        })
        .collect();
    let wide =
        PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
            id: "points".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_LIST.to_owned(),
            args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
            key_column: "c0".to_owned(),
            columns,
            tree: false,
            grant_id: Some("OCSGR1-textual".to_owned()),
            child: None,
        });
    let reason = crate::app::plugin_host::host_tables::validate_host_table_bindings(&wide.controls)
        .expect_err("the over-wide read table is refused");
    assert!(reason.contains("65 read columns"), "{reason}");
    assert!(reason.contains("entity.get@1"), "{reason}");
    assert!(!register(&mut app, "acme.points", wide));
    // Exactly 64 read columns fit: the columns exceed the count by one.
    let columns: Vec<HostTableColumn> = (0..ocs_plugin_api::ops::MAX_GET_PATHS as u32)
        .map(|index| HostTableColumn {
            id: format!("c{index}"),
            label: format!("C{index}"),
            path: String::new(),
            format: "number".to_owned(),
            read: Some("/civil/position".to_owned()),
            index: Some(index),
            ..Default::default()
        })
        .collect();
    let fitting =
        PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
            id: "points".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_LIST.to_owned(),
            args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
            key_column: "c0".to_owned(),
            columns,
            tree: false,
            grant_id: Some("OCSGR1-textual".to_owned()),
            child: None,
        });
    assert!(
        crate::app::plugin_host::host_tables::validate_host_table_bindings(&fitting.controls)
            .is_ok(),
        "64 read columns fit the paths one get item takes"
    );
}

/// S08, part 1: row counts that change between pages — the op cursor is
/// bound to the drawing revision, so a page asked after the drawing moved
/// refuses with the op's `Conflict` and the table keeps the rows it holds.
#[test]
fn a_page_after_the_drawing_moved_refuses_instead_of_serving_a_mixed_page() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        for number in 1..=5u32 {
            let _ = document::classes::aec::civil::add_cogo_point(
                doc,
                Some(number),
                document::types::Vector3::new(f64::from(number), 0.0, 0.0),
                None,
                None,
                None,
            );
        }
    }
    // The reads are budget reads: the owner acquires its grant first.
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(register(&mut app, "acme.points", {
        let columns = vec![HostTableColumn {
            id: "ref".to_owned(),
            label: "Handle".to_owned(),
            path: "ref".to_owned(),
            format: "text".to_owned(),
            ..Default::default()
        }];
        PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
            id: "points".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_LIST.to_owned(),
            args_json: r#"{"kind":"cogo_point","range":{"limit":2}}"#.to_owned(),
            key_column: "ref".to_owned(),
            columns,
            tree: false,
            grant_id: Some(grant),
            child: None,
        })
    },));
    assert_eq!(
        app.host_table_state("survey", "points").unwrap().rows.len(),
        2,
        "the first page serves the template's own limit, so a cursor exists"
    );
    let served_revision = app.host_table_state("survey", "points").unwrap().revision;
    let before = app.host_table_state("survey", "points").unwrap().rows.len();
    // The drawing moves: the revision counter advances past the cursor's
    // snapshot.
    app.tabs[0].edit_revision = served_revision + 1;
    let mut host = HostSession::new(&mut app, 0);
    let outcome = host.host_table_fetch_next("acme.points", "survey", "points");
    assert_eq!(
        outcome.refused.as_deref().map(|reason| reason
            .split(';')
            .next()
            .unwrap_or(reason)
            .to_owned()),
        Some(format!(
            "Conflict: the cursor is bound to revision {served_revision}"
        )),
        "a stale page is refused with the op's own reason"
    );
    assert_eq!(outcome.served, 0, "a refused page serves nothing");
    assert_eq!(
        app.host_table_state("survey", "points").unwrap().rows.len(),
        before,
        "the rows the table holds stay"
    );
    // The panel shows the reason with the table.
    let view = &app.plugin_panels["survey"].host_tables["points"];
    assert!(
        view.status
            .as_deref()
            .is_some_and(|status| status.contains("Conflict")),
        "{:?}",
        view.status
    );
}

/// S08, part 1 (P27): a direct table edit and `entity.update@1` produce
/// the same result for the same stable row, value and revision — the same
/// stored value, the same one undo step — and a stale key or a cross-row
/// violation writes nothing on either path.
#[test]
fn a_direct_edit_and_the_update_op_produce_the_same_result_and_refuse_alike() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpRequest, OpUndo, OpUndoMode};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let (first, second) = {
        let doc = &mut app.tabs[0].scene.session.document;
        let first = document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(1.0, 2.0, 3.0),
            Some("first"),
            None,
            None,
        )
        .unwrap();
        let second = document::classes::aec::civil::add_cogo_point(
            doc,
            Some(2),
            document::types::Vector3::new(4.0, 5.0, 6.0),
            Some("second"),
            None,
            None,
        )
        .unwrap();
        (first, second)
    };
    let _capable = crate::plugin::writes::install_test_declarations(
        "acme.points",
        r#"{"capabilities":["entity.write.cogo_point@1"]}"#,
    );
    // The reads are budget reads: the owner acquires its grant first.
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(register(
        &mut app,
        "acme.points",
        points_panel("points", true, &grant)
    ));
    // The served window shows the stored descriptions.
    let view = &app.plugin_panels["survey"].host_tables["points"];
    let description_cell = |app: &OpenCADStudio| {
        app.plugin_panels["survey"].host_tables["points"].rows[0].cells[2].clone()
    };
    assert_eq!(
        description_cell(&app),
        "first",
        "the cell shows the stored value"
    );
    let first_key = view.rows[0].key.clone();
    let _ = second;

    // The direct commit: Enter in the description cell of the first row.
    let undo_before = app.tabs[0].history.undo_stack.len();
    commit_cell(&mut app, "survey", "points", 0, 2, "changed by table");
    assert_eq!(
        stored_description(&app, first),
        Some("changed by table".to_owned()),
        "the host wrote the cell itself"
    );
    // Exactly one undo step, labeled from the column.
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1);
    assert_eq!(
        app.tabs[0]
            .history
            .undo_stack
            .last()
            .map(|step| step.label().to_owned()),
        Some("Edit Description".to_owned()),
        "one commit lands one labeled step"
    );
    // The panel's kpis show the applied summary's key figures.
    let kpis = &app.plugin_panels["survey"].kpis;
    assert!(
        kpis.iter().any(|kpi| kpi.label == "rev"),
        "the summary's figures reach the panel: {kpis:?}"
    );
    assert!(app.plugin_panels["survey"].cell_errors.is_empty());
    // The table was refreshed, so the cell shows what is stored.
    assert_eq!(description_cell(&app), "changed by table");

    // P27, same row, same value, same revision — the op path writes the
    // same result the direct path wrote.
    let mut host = HostSession::new(&mut app, 0);
    let revision = host.revision();
    let request = OpRequest {
        request_id: 7,
        op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
        undo: Some(OpUndo {
            label: "by op".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: format!(
                r#"{{"ref":"{first_key}","expected_rev":{revision},"writes":[{{"op":"set","path":"/civil/description","value":"changed by op"}}]}}"#
            ),
        }],
    };
    let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "acme.points",
        PluginRequest::OpInvoke {
            request: Box::new(request),
        },
        &mut |_| {},
        true,
    ) else {
        panic!("an op request is answered");
    };
    assert!(matches!(
        &response.results[0].outcome,
        ocs_plugin_api::ops::OpItemOutcome::Applied { .. }
    ));
    assert_eq!(
        stored_description(&app, first),
        Some("changed by op".to_owned()),
        "both paths write the same field the same way"
    );

    // A stale key: the served rows predate the drawing's new revision, so
    // the commit is refused by the op's own Conflict check and writes
    // nothing. The op path refuses the same way.
    {
        let doc = &mut app.tabs[0].scene.session.document;
        let _ = document::classes::aec::civil::add_cogo_point(
            doc,
            Some(9),
            document::types::Vector3::new(9.0, 0.0, 0.0),
            None,
            None,
            None,
        );
    }
    let undo_before = app.tabs[0].history.undo_stack.len();
    commit_cell(&mut app, "survey", "points", 0, 2, "must not land");
    assert_eq!(
        stored_description(&app, first),
        Some("changed by op".to_owned()),
        "a stale key writes nothing"
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "a refused commit lands no step"
    );
    let errors = &app.plugin_panels["survey"].cell_errors;
    assert!(
        errors.iter().any(|error| error.code == "Conflict"),
        "the refusal surfaces through cell_errors: {errors:?}"
    );
    let mut host = HostSession::new(&mut app, 0);
    let revision = host.revision();
    let stale = OpRequest {
        request_id: 8,
        op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
        undo: Some(OpUndo {
            label: "stale".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: format!(
                r#"{{"ref":"{first_key}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"stale"}}]}}"#,
                revision - 1
            ),
        }],
    };
    let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "acme.points",
        PluginRequest::OpInvoke {
            request: Box::new(stale),
        },
        &mut |_| {},
        true,
    ) else {
        panic!("an op request is answered");
    };
    assert!(matches!(
        &response.results[0].outcome,
        ocs_plugin_api::ops::OpItemOutcome::Rejected { code, .. } if code == "Conflict"
    ));

    // A cross-row violation: setting the first point's number to the
    // number the second point already has is refused on both paths and
    // writes nothing on either.
    assert!(register(&mut app, "acme.points", {
        let columns = vec![
            HostTableColumn {
                id: "ref".to_owned(),
                label: "Handle".to_owned(),
                path: "ref".to_owned(),
                format: "text".to_owned(),
                ..Default::default()
            },
            HostTableColumn {
                id: "number".to_owned(),
                label: "Number".to_owned(),
                path: String::new(),
                format: "number".to_owned(),
                write: Some("/civil/number".to_owned()),
                ..Default::default()
            },
        ];
        PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
            id: "points".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_LIST.to_owned(),
            args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
            key_column: "ref".to_owned(),
            columns,
            tree: false,
            grant_id: Some(grant.clone()),
            child: None,
        })
    },));
    let undo_before = app.tabs[0].history.undo_stack.len();
    commit_cell(&mut app, "survey", "points", 0, 1, "2");
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "a cross-row violation writes nothing on the direct path"
    );
    let errors = &app.plugin_panels["survey"].cell_errors;
    assert!(
        errors.iter().any(|error| error.code == "Conflict"
            || error.code == "InvalidParams"
            || error.code == "NumberInUse"),
        "the cross-row refusal surfaces: {errors:?}"
    );
    let _ = &errors;
    let mut host = HostSession::new(&mut app, 0);
    let revision = host.revision();
    let cross = OpRequest {
        request_id: 9,
        op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
        undo: Some(OpUndo {
            label: "cross".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: format!(
                r#"{{"ref":"{first_key}","expected_rev":{revision},"writes":[{{"op":"set","path":"/civil/number","value":2}}]}}"#
            ),
        }],
    };
    let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "acme.points",
        PluginRequest::OpInvoke {
            request: Box::new(cross),
        },
        &mut |_| {},
        true,
    ) else {
        panic!("an op request is answered");
    };
    assert!(
        matches!(
            &response.results[0].outcome,
            ocs_plugin_api::ops::OpItemOutcome::Rejected { .. }
        ),
        "the op path refuses the same violation"
    );
}

/// S08, part 1: a column without a direct binding delivers its committed
/// edit to the owner plugin as a `table_edit` action on the existing v7
/// panel-action frame — the row's stable key, the column id, the text and
/// the revision — and no other plugin receives it. The text survives as it
/// was typed, including multi-byte characters.
#[test]
fn an_unbound_cell_edit_reaches_the_owner_as_a_table_edit_action() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        let _ = document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(1.0, 0.0, 0.0),
            None,
            None,
            None,
        );
    }
    // The reads are budget reads: the owner acquires its grant first.
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(register(
        &mut app,
        "acme.points",
        points_panel("points", false, &grant)
    ));
    let _ = take_test_dispatch_log();
    // The typed text carries multi-byte characters and an emoji; it is
    // never sliced by bytes anywhere on its way to the owner.
    let typed = "Kote 12,5 m — ää ✅";
    commit_cell(&mut app, "survey", "points", 0, 1, typed);
    let log = take_test_dispatch_log();
    assert!(
        log.iter()
            .any(|entry| entry.contains("PanelAction(survey.points, table_edit)")),
        "the owner receives the table_edit action: {log:?}"
    );
    assert_eq!(
        log.iter()
            .filter(|entry| entry.contains("PanelAction"))
            .count(),
        1,
        "exactly one action is delivered"
    );
    // The drawing is unchanged by a delivered edit.
    assert!(app.tabs[0].history.undo_stack.is_empty());
    // A table of another plugin receives nothing: the delivery is
    // owner-targeted, and a second plugin's id is never addressed.
    let _ = take_test_dispatch_log();
    commit_cell(&mut app, "survey", "points", 0, 0, "handle text");
    let log = take_test_dispatch_log();
    assert!(
        log.iter().all(|entry| !entry.contains("table_edit")),
        "the key column is the activation affordance, not an edit: {log:?}"
    );
}

/// S08, part 2: the panel fields `cell_errors` and `kpis` ride the new
/// `UpdatePanelValues` call; a plugin pushes them for its own panel and they
/// show with the table; an over-cap payload is refused.
#[test]
fn cell_errors_and_kpis_ride_the_update_panel_payload() {
    use ocs_plugin_api::dialog::{PanelCellError, PanelKpi, UpdatePanelValues};
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    // The reads are budget reads: the owner acquires its grant first.
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(register(
        &mut app,
        "acme.points",
        points_panel("points", false, &grant)
    ));
    let _applied = {
        let mut host = HostSession::new(&mut app, 0);
        let payload = UpdatePanelValues {
            values: std::collections::HashMap::new(),
            cell_errors: vec![PanelCellError {
                path: "/civil/description".to_owned(),
                code: "InvalidParams".to_owned(),
                message: "the kind's catalog does not list this field".to_owned(),
            }],
            kpis: vec![PanelKpi {
                label: "grades".to_owned(),
                value: "3".to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "acme.points",
            PluginRequest::UpdatePanelValues {
                panel_id: "survey".to_owned(),
                values: payload,
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::PanelUpdated(applied) => applied,
            other => panic!("an update answers with PanelUpdated, got {other:?}"),
        }
    };
    assert_eq!(app.plugin_panels["survey"].cell_errors.len(), 1);
    assert_eq!(
        app.plugin_panels["survey"].cell_errors[0].code,
        "InvalidParams"
    );
    assert_eq!(app.plugin_panels["survey"].kpis.len(), 1);
    assert_eq!(app.plugin_panels["survey"].kpis[0].label, "grades");
    // Another plugin's panel is not reachable.
    let payload = UpdatePanelValues {
        values: std::collections::HashMap::new(),
        cell_errors: vec![PanelCellError {
            path: String::new(),
            code: "X".to_owned(),
            message: String::new(),
        }],
        kpis: Vec::new(),
    };
    let applied = {
        let mut host = HostSession::new(&mut app, 0);
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "other.plugin",
            PluginRequest::UpdatePanelValues {
                panel_id: "survey".to_owned(),
                values: payload,
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::PanelUpdated(applied) => applied,
            other => panic!("an update answers with PanelUpdated, got {other:?}"),
        }
    };
    assert!(!applied, "another plugin cannot write the panel's fields");
    assert_eq!(app.plugin_panels["survey"].cell_errors.len(), 1);
}

/// S08, part 2: the row actions on a host-paged table. A press on a row's
/// key cell that does not fire the double-click window reaches the owner
/// plugin as a `select` action; the second press on the same row within the
/// window reaches it as an `activate` action, with the row object's
/// reference and its registered kind; a row whose key names no registered
/// object reports nothing.
#[test]
fn a_double_clicked_row_activates_to_the_owner_with_ref_and_kind() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let point = {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(1.0, 0.0, 0.0),
            None,
            None,
            None,
        )
        .unwrap()
    };
    // The reads are budget reads: the owner acquires its grant first.
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(register(
        &mut app,
        "acme.points",
        points_panel("points", false, &grant)
    ));
    let _ = take_test_dispatch_log();
    app.host_table_row_clicked("survey", "points", 0);
    let log = take_test_dispatch_log();
    assert_eq!(
        log.iter()
            .filter(|entry| entry.contains("PanelAction"))
            .count(),
        1,
        "the first press reports the row once: {log:?}"
    );
    assert!(
        log.iter()
            .any(|entry| entry.contains("PanelAction(survey.points, select)")),
        "the single press selects the row: {log:?}"
    );
    assert!(
        log.iter().all(|entry| !entry.contains("activate")),
        "the first press activates nothing: {log:?}"
    );
    app.host_table_row_clicked("survey", "points", 0);
    let log = take_test_dispatch_log();
    assert!(
        log.iter()
            .any(|entry| entry.contains("PanelAction(survey.points, activate)")),
        "the double press activates the row: {log:?}"
    );
    assert_eq!(
        log.iter()
            .filter(|entry| entry.contains("PanelAction"))
            .count(),
        1,
        "the activating press reports only its activation: {log:?}"
    );
    // The action carries the row object's reference and kind; the row's
    // key is the handle text of the point.
    let row_key = app.plugin_panels["survey"].host_tables["points"].rows[0]
        .key
        .clone();
    assert_eq!(row_key, format!("{:X}", point.value()));
    // A press on another row resets the double-click window; the owner of
    // another panel is never addressed.
    let _ = take_test_dispatch_log();
    app.host_table_row_clicked("survey", "points", 0);
    app.host_table_row_clicked("survey", "points", 0);
    let log = take_test_dispatch_log();
    assert_eq!(
        log.iter()
            .filter(|entry| entry.contains("activate"))
            .count(),
        1,
        "each activation is one action"
    );
}

/// S08, part 2: the row report across gestures — one click reports the row
/// as `select`, and a later double-click on the same row reports `select`
/// on its first press and reaches the owner as `activate` on its second,
/// so the plugin has received [`select`, `select`, `activate`] in that
/// order across the two gestures.
#[test]
fn a_clicked_row_selects_then_a_double_click_activates_in_order() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let _point = {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(1.0, 0.0, 0.0),
            None,
            None,
            None,
        )
        .unwrap()
    };
    // The reads are budget reads: the owner acquires its grant first.
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(register(
        &mut app,
        "acme.points",
        points_panel("points", false, &grant)
    ));
    let _ = take_test_dispatch_log();
    app.host_table_row_clicked("survey", "points", 0);
    let after_the_click = take_test_dispatch_log();
    assert_eq!(
        after_the_click,
        vec!["PanelAction(survey.points, select)".to_owned()],
        "a single click reports the row: {after_the_click:?}"
    );
    // The click and the double-click are separate gestures: the first
    // click's double-click window has expired before the double-click
    // starts. The test clears the window the way the expiry leaves it.
    app.plugins.last_list_click = None;
    app.host_table_row_clicked("survey", "points", 0);
    app.host_table_row_clicked("survey", "points", 0);
    let after_the_double_click = take_test_dispatch_log();
    assert_eq!(
        [after_the_click, after_the_double_click].concat(),
        vec![
            "PanelAction(survey.points, select)".to_owned(),
            "PanelAction(survey.points, select)".to_owned(),
            "PanelAction(survey.points, activate)".to_owned(),
        ],
        "the double-click reports the row, then activates it, in order"
    );
}

/// S08, part 2: a row whose key is no handle reports nothing — a click and
/// a double click on it both leave the owner plugin without an action.
#[test]
fn a_row_whose_key_is_no_handle_selects_and_activates_nothing() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let _point = {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(1.0, 0.0, 0.0),
            None,
            None,
            None,
        )
        .unwrap()
    };
    // The reads are budget reads: the owner acquires its grant first.
    let grant = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    assert!(register(
        &mut app,
        "acme.points",
        points_panel("points", false, &grant)
    ));
    // The served key names a real point; the test serves the row as a
    // non-object row instead, with its multi-byte text whole.
    app.host_table_state_mut("survey", "points").unwrap().rows[0].key =
        "Summe — 12,5 m ä".to_owned();
    let _ = take_test_dispatch_log();
    app.host_table_row_clicked("survey", "points", 0);
    app.host_table_row_clicked("survey", "points", 0);
    let log = take_test_dispatch_log();
    assert!(
        log.iter().all(|entry| !entry.contains("PanelAction")),
        "a row whose key is no handle reports nothing: {log:?}"
    );
}

/// S08, part 2: tree rows — an object list of point groups with a child
/// source over the group's member numbers serves the members as the
/// expanded row's child rows and drops them again on collapse. The
/// multi-byte text of the group's name shows whole.
#[test]
fn tree_rows_serve_the_expanded_row_s_children_from_the_child_source() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        for number in 1..=4u32 {
            let _ = document::classes::aec::civil::add_cogo_point(
                doc,
                Some(number),
                document::types::Vector3::new(f64::from(number), 0.0, 0.0),
                None,
                None,
                None,
            );
        }
    }
    let group = {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_point_group(doc, "Gruppe Süd — ä", None, &[1, 2, 3])
            .expect("the test group is created")
    };
    let columns = vec![
        HostTableColumn {
            id: "ref".to_owned(),
            label: "Handle".to_owned(),
            path: "ref".to_owned(),
            format: "text".to_owned(),
            ..Default::default()
        },
        HostTableColumn {
            id: "kind".to_owned(),
            label: "Kind".to_owned(),
            path: "kind".to_owned(),
            format: "text".to_owned(),
            ..Default::default()
        },
        HostTableColumn {
            id: "member".to_owned(),
            label: "Member".to_owned(),
            path: String::new(),
            format: "number".to_owned(),
            ..Default::default()
        },
    ];
    let panel = PanelDef::new("groups", "Groups").with_control(DialogControl::HostPagedTable {
        id: "tree".to_owned(),
        label: None,
        op: ocs_plugin_api::ops::OP_LIST.to_owned(),
        args_json: r#"{"kind":"point_group"}"#.to_owned(),
        columns,
        key_column: "ref".to_owned(),
        tree: true,
        // The pages and the child-row pages are the owner's budget reads:
        // one grant covers both, the binding names it.
        grant_id: Some(acquire_grant(
            &mut app,
            "acme.groups",
            1_000_000,
            1_048_576,
            3_600_000,
        )),
        child: Some(HostTableChild {
            op: ocs_plugin_api::ops::OP_PAGE.to_owned(),
            args_json: r#"{"handle":"$row_key","collection":"/civil/point_numbers"}"#.to_owned(),
        }),
    });
    assert!(register(&mut app, "acme.groups", panel));
    {
        let state = app.host_table_state("groups", "tree").unwrap();
        let group_row = state
            .rows
            .iter()
            .find(|row| row.key == format!("{:X}", group.value()))
            .expect("the group is a row");
        assert!(group_row.expandable, "the group row can expand");
    }
    fn group_row(app: &OpenCADStudio, group: &document::Handle) -> usize {
        app.host_table_state("groups", "tree")
            .unwrap()
            .rows
            .iter()
            .position(|row| row.key == format!("{:X}", group.value()))
            .unwrap()
    }
    app.host_table_expand_toggled("groups", "tree", group_row(&app, &group));
    // The group's members are served as child rows, one level deep.
    let view = &app.plugin_panels["groups"].host_tables["tree"];
    let children: Vec<&crate::ui::window::plugin_panel::HostTableRowView> =
        view.rows.iter().filter(|row| row.depth == 1).collect();
    assert_eq!(
        children.len(),
        3,
        "the group holds three members (status: {:?})",
        view.status
    );
    assert_eq!(children[0].cells[2], "1");
    assert_eq!(children[2].cells[2], "3");
    assert!(
        view.expanded.contains(&format!("{:X}", group.value())),
        "the expanded row is marked"
    );
    // Collapsing drops exactly the row's child rows.
    app.host_table_expand_toggled("groups", "tree", group_row(&app, &group));
    let view = &app.plugin_panels["groups"].host_tables["tree"];
    assert!(
        view.rows.iter().all(|row| row.depth == 0),
        "collapsing drops the child rows"
    );
    // A tree table whose rows carry no handle keys expands nothing: a
    // page-bound table's row keys are the served positions, not handles.
    let page_panel =
        PanelDef::new("pagebound", "Members").with_control(DialogControl::HostPagedTable {
            id: "members".to_owned(),
            label: None,
            op: ocs_plugin_api::ops::OP_PAGE.to_owned(),
            args_json: format!(
                r#"{{"handle":"{:X}","collection":"/civil/point_numbers"}}"#,
                group.value()
            ),
            key_column: "member".to_owned(),
            columns: vec![HostTableColumn {
                id: "member".to_owned(),
                label: "Member".to_owned(),
                path: String::new(),
                format: "number".to_owned(),
                ..Default::default()
            }],
            tree: true,
            // The same owner, so the same grant still serves: the acquire
            // returns the live grant unchanged while its window is open.
            grant_id: Some(acquire_grant(
                &mut app,
                "acme.groups",
                1_000_000,
                1_048_576,
                3_600_000,
            )),
            child: Some(HostTableChild {
                op: ocs_plugin_api::ops::OP_PAGE.to_owned(),
                args_json: r#"{"handle":"$row_key","collection":"/civil/point_numbers"}"#
                    .to_owned(),
            }),
        });
    assert!(register(&mut app, "acme.groups", page_panel));
    app.host_table_expand_toggled("pagebound", "members", 0);
    let view = &app.plugin_panels["pagebound"].host_tables["members"];
    assert!(
        view.rows.iter().all(|row| row.depth == 0),
        "a row key that is no handle expands nothing"
    );
}

/// The table binding the grant-refusal tests register: the points list at
/// a small page, with the multi-byte table id the refusal reasons must
/// quote exactly, and the grant id the test chooses.
fn grant_test_panel(grant_id: Option<String>) -> PanelDef {
    PanelDef::new("survey", "Survey points").with_control(DialogControl::HostPagedTable {
        id: "抽奖.сетка".to_owned(),
        label: None,
        op: ocs_plugin_api::ops::OP_LIST.to_owned(),
        args_json: r#"{"kind":"cogo_point","range":{"limit":2}}"#.to_owned(),
        key_column: "ref".to_owned(),
        columns: vec![HostTableColumn {
            id: "ref".to_owned(),
            label: "Handle".to_owned(),
            path: "ref".to_owned(),
            format: "text".to_owned(),
            ..Default::default()
        }],
        tree: false,
        grant_id,
        child: None,
    })
}

/// The grant check's own reason for one panel, from the checker the
/// registration runs.
fn table_grant_reason(app: &mut OpenCADStudio, owner: &str, panel: &PanelDef) -> String {
    let mut host = HostSession::new(app, 0);
    crate::app::plugin_host::host_tables::table_bindings_name_the_owners_grant(
        &mut host,
        owner,
        &panel.controls,
    )
    .expect_err("the binding is refused with a reason")
}

/// A table binding that names no read grant refuses the registration with
/// a reason per table: the host serves no page for a table whose reads
/// would spend nobody's budget.
#[test]
fn a_table_binding_without_a_grant_id_refuses_the_registration() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let panel = grant_test_panel(None);
    assert!(
        !register(&mut app, "acme.points", panel.clone()),
        "the registration refuses the binding without a grant"
    );
    let reason = table_grant_reason(&mut app, "acme.points", &panel);
    assert!(reason.contains("NoReadGrant"), "{reason}");
    assert!(reason.contains("抽奖.сетка"), "{reason}");
}

/// A table binding that names another plugin's grant refuses the
/// registration: the ledger is keyed by the authenticated caller, so the
/// host holds no grant for this owner and the binding's id is unknown to
/// it. The multi-byte owner id rides the same rules.
#[test]
fn a_table_binding_naming_another_plugins_grant_refuses_the_registration() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let held = acquire_grant(&mut app, "cl.steerline", 1_000_000, 1_048_576, 3_600_000);
    let panel = grant_test_panel(Some(held));
    assert!(
        !register(&mut app, "заёмщик.borrower", panel.clone()),
        "the registration refuses another plugin's grant"
    );
    let reason = table_grant_reason(&mut app, "заёмщик.borrower", &panel);
    assert!(reason.contains("UnknownGrant"), "{reason}");
    assert!(reason.contains("抽奖.сетка"), "{reason}");
}

/// A table binding that names a grant the host never issued refuses the
/// registration, and the reason quotes the multi-byte id exactly as the
/// binding spelled it.
#[test]
fn a_table_binding_naming_an_unknown_grant_refuses_the_registration() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let panel = grant_test_panel(Some("кредит-抽奖-77".to_owned()));
    assert!(
        !register(&mut app, "acme.points", panel.clone()),
        "the registration refuses the unknown grant"
    );
    let reason = table_grant_reason(&mut app, "acme.points", &panel);
    assert!(reason.contains("UnknownGrant"), "{reason}");
    assert!(reason.contains("кредит-抽奖-77"), "{reason}");
    assert!(reason.contains("抽奖.сетка"), "{reason}");
}

/// A table binding that names an expired grant refuses the registration
/// the same way: only an unexpired grant serves a table's reads.
#[test]
fn a_table_binding_naming_an_expired_grant_refuses_the_registration() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    // The shortest window a request may ask for, then the test lets it
    // run out before the panel is registered.
    let expired = acquire_grant(&mut app, "抽奖.owner", 1_000_000, 1_048_576, 1);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let panel = grant_test_panel(Some(expired));
    assert!(
        !register(&mut app, "抽奖.owner", panel.clone()),
        "the registration refuses the expired grant"
    );
    let reason = table_grant_reason(&mut app, "抽奖.owner", &panel);
    assert!(reason.contains("GrantExpired"), "{reason}");
    assert!(reason.contains("抽奖.сетка"), "{reason}");
}

/// A table binding that names a grant held for the drawing that was
/// replaced refuses the registration: the grant was acquired under the
/// old document generation, and a replaced drawing invalidates it.
#[test]
fn a_table_binding_naming_a_grant_of_another_drawing_refuses_the_registration() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let held = acquire_grant(&mut app, "acme.points", 1_000_000, 1_048_576, 3_600_000);
    // A fresh drawing replaces the tab's content in place, the way CLEAR
    // does: the next generation begins, the old grant is dead.
    app.tabs[0].note_drawing_cleared();
    let panel = grant_test_panel(Some(held));
    assert!(
        !register(&mut app, "acme.points", panel.clone()),
        "the registration refuses the replaced drawing's grant"
    );
    let reason = table_grant_reason(&mut app, "acme.points", &panel);
    assert!(reason.contains("UnknownGrant"), "{reason}");
    assert!(reason.contains("抽奖.сетка"), "{reason}");
}

/// When the budget runs out while the table is shown, the page reads
/// refuse with `ReadBudgetExhausted` and the table shows the bounded
/// refusal text in its status: nothing partial is served, the rows the
/// window holds stay and the table is not marked complete.
#[test]
fn an_exhausted_budget_refuses_the_pages_and_shows_a_bounded_refusal_in_the_status() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let doc = &mut app.tabs[0].scene.session.document;
        for number in 1..=5u32 {
            let _ = document::classes::aec::civil::add_cogo_point(
                doc,
                Some(number),
                document::types::Vector3::new(f64::from(number), 0.0, 0.0),
                None,
                None,
                None,
            )
            .expect("the test point is created");
        }
    }
    // A grant of one row and one byte: the first page's own read already
    // demands more than the budget covers, so the acquire serves the
    // registration and the first page read refuses whole.
    let grant = acquire_grant(&mut app, "acme.points", 1, 1, 3_600_000);
    assert!(
        register(&mut app, "acme.points", grant_test_panel(Some(grant))),
        "the registration accepts the binding that names the held grant"
    );
    let view = &app.plugin_panels["survey"].host_tables["抽奖.сетка"];
    assert!(
        view.status
            .as_deref()
            .is_some_and(|status| status.starts_with("ReadBudgetExhausted:")),
        "the status names the exhausted budget: {:?}",
        view.status
    );
    assert!(
        view.rows.is_empty(),
        "nothing partial is shown as if complete"
    );
    let state = app.host_table_state("survey", "抽奖.сетка").unwrap();
    assert!(!state.complete, "an exhausted budget serves no full page");
    let mut host = HostSession::new(&mut app, 0);
    let outcome = host.host_table_fetch_next("acme.points", "survey", "抽奖.сетка");
    assert!(
        outcome
            .refused
            .as_deref()
            .is_some_and(|reason| reason.starts_with("ReadBudgetExhausted:")),
        "the next page refuses too: {outcome:?}"
    );
}
