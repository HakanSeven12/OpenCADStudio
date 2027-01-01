//! Every automation action (`{"op":"action"}`), sent with valid and invalid
//! arguments to a new drawing with no dialog open. A new action needs a row.

use super::{tests::request, OpenCADStudio};
use serde_json::{json, Value};

/// What the action answers.
#[derive(Clone, Copy, Debug)]
enum Want {
    Completed,
    /// Done, and a dialog is still open.
    WaitingInput,
    /// Failed with no error code (the command line refused it).
    Failed,
    Code(&'static str),
}
use Want::*;

struct Row {
    name: &'static str,
    /// Commands run before the action.
    setup: &'static [&'static str],
    /// The request fields other than `op` and `name`, as JSON.
    args: &'static str,
    want: Want,
    /// What the action changed, when the reply alone does not show it.
    then: Option<fn(&mut OpenCADStudio) -> bool>,
}

const fn row(name: &'static str, args: &'static str, want: Want) -> Row {
    Row {
        name,
        setup: &[],
        args,
        want,
        then: None,
    }
}

const fn row_then(
    name: &'static str,
    setup: &'static [&'static str],
    args: &'static str,
    want: Want,
    then: fn(&mut OpenCADStudio) -> bool,
) -> Row {
    Row {
        name,
        setup,
        args,
        want,
        then: Some(then),
    }
}

fn entity_count(app: &mut OpenCADStudio) -> u64 {
    app.automation_op(r#"{"op":"entities"}"#)["total"]
        .as_u64()
        .unwrap()
}

fn layer_zero(app: &mut OpenCADStudio) -> Value {
    let layers = app.automation_op(r#"{"op":"layers"}"#);
    layers["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|layer| layer["name"] == "0")
        .cloned()
        .unwrap()
}

/// A new drawing as each row starts from: the toggles compare with it.
fn fresh() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    // Headless, the viewport has no size and every pointer is outside it.
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app
}

fn current_layout(app: &mut OpenCADStudio) -> String {
    app.tabs[app.active_tab]
        .scene
        .session
        .current_layout
        .clone()
}

const LINE: &[&str] = &["LINE 0,0 10,0 "];

const ROWS: &[Row] = &[
    // Dialog answers with nothing to answer are no-ops.
    row("close_modal", "{}", Completed),
    row("recovery_accept", "{}", Completed),
    row("conversion_loss_save_anyway", "{}", Completed),
    row("conversion_loss_back", "{}", Completed),
    row("external_change_reload", "{}", Completed),
    row("external_change_overwrite", "{}", Completed),
    row("external_change_save_as", "{}", Completed),
    row("external_change_cancel", "{}", Completed),
    // The actions of one dialog refuse while it is closed.
    row("pdf_dialog_ok", "{}", Code("no_dialog")),
    row("txt2mtxt_settings", r#"{"value":"ok"}"#, Code("no_dialog")),
    row("matchprop_settings", r#"{"value":"ok"}"#, Code("no_dialog")),
    row(
        "view_background",
        r#"{"value":"cancel"}"#,
        Code("no_dialog"),
    ),
    row("image_adjust", r#"{"value":"cancel"}"#, Code("no_dialog")),
    row("import_file_dialog", r#"{"value":"ok"}"#, Code("no_dialog")),
    row(
        "pdf_import_dialog",
        r#"{"value":"cancel"}"#,
        Code("no_dialog"),
    ),
    row("dgn_import_dialog", r#"{"value":"ok"}"#, Code("no_dialog")),
    row("tds_import_dialog", r#"{"value":"ok"}"#, Code("no_dialog")),
    row(
        "tds_material_dialog",
        r#"{"value":"first"}"#,
        Code("no_dialog"),
    ),
    row("tds_map_dialog", r#"{"value":"ok"}"#, Code("no_dialog")),
    row("hatch_panel", r#"{"value":"angle=45"}"#, Code("no_dialog")),
    row(
        "hatch_boundary_warning",
        r#"{"value":"close"}"#,
        Code("no_dialog"),
    ),
    row(
        "extraction_outdated",
        r#"{"value":"skip"}"#,
        Code("no_dialog"),
    ),
    row("print_all", r#"{"value":"ok"}"#, Code("no_dialog")),
    row("print_all", "{}", Code("invalid_request")),
    row("data_link_manager", r#"{"value":"new"}"#, Code("no_dialog")),
    row("data_extraction", r#"{"value":"next"}"#, Code("no_dialog")),
    row("refedit_dialog", r#"{"value":"ok"}"#, Code("no_dialog")),
    row(
        "pdf_password_dialog",
        r#"{"value":"cancel"}"#,
        Code("no_dialog"),
    ),
    row(
        "dim_inspect_dialog",
        r#"{"value":"label=A"}"#,
        Code("no_dialog"),
    ),
    row(
        "table_cell_dialog",
        r#"{"value":"color=red"}"#,
        Code("no_dialog"),
    ),
    row("table_cell_warning", r#"{"value":"ok"}"#, Code("no_dialog")),
    row(
        "table_cell_entry",
        r#"{"value":"cancel"}"#,
        Code("no_dialog"),
    ),
    row(
        "hyperlink_dialog",
        r#"{"value":"address=x"}"#,
        Code("no_dialog"),
    ),
    row(
        "object_scale_dialog",
        r#"{"value":"ok"}"#,
        Code("no_dialog"),
    ),
    row(
        "mleader_style_dialog",
        r#"{"value":"select=Standard"}"#,
        Code("no_dialog"),
    ),
    row(
        "dimstyle_dialog",
        r#"{"value":"select=Standard"}"#,
        Code("no_dialog"),
    ),
    row("anno_scale_prompt", r#"{"value":"ok"}"#, Code("no_dialog")),
    row("points_settings", r#"{"value":"cancel"}"#, Code("not_open")),
    row("points_settings", "{}", Code("invalid_request")),
    row("traverse_editor", r#"{"value":"draw=sideways"}"#, Code("invalid_value")),
    row("traverse_editor", "{}", Code("invalid_request")),
    row("traverse_adjust", r#"{"value":"apply=Nope"}"#, Code("invalid_value")),
    row("traverse_adjust", "{}", Code("invalid_request")),
    row(
        "points_tool_dialog",
        r#"{"value":"name=G"}"#,
        Code("no_dialog"),
    ),
    row("points_tool_dialog", "{}", Code("invalid_request")),
    row(
        "surface_list_dialog",
        r#"{"value":"ok"}"#,
        Code("no_dialog"),
    ),
    row("surface_dialog", r#"{"value":"ok"}"#, Code("no_dialog")),
    row("surface_detail_dialog", r#"{"value":"keep"}"#, Code("no_dialog")),
    row("parcel_dialog", r#"{"value":"ok"}"#, Code("no_dialog")),
    row("mtext_dialog", r#"{"value":"first=1"}"#, Code("no_dialog")),
    row("mtext_dialog", "{}", Code("invalid_request")),
    row(
        "text_style_dialog",
        r#"{"value":"select=Standard"}"#,
        Code("no_dialog"),
    ),
    row(
        "scale_list_dialog",
        r#"{"value":"select=0"}"#,
        Code("no_dialog"),
    ),
    row("spell_dialog", r#"{"value":"close"}"#, Code("no_dialog")),
    row(
        "find_replace_dialog",
        r#"{"value":"search=x"}"#,
        Code("no_dialog"),
    ),
    row("find_replace_dialog", "{}", Code("invalid_request")),
    row(
        "pdf_shx_settings",
        r#"{"value":"cancel"}"#,
        Code("no_dialog"),
    ),
    row("pdf_page_select", r#"{"value":"1"}"#, Code("no_dialog")),
    row("pdf_page_select", "{}", Code("invalid_request")),
    row("dialog_ok", "{}", Code("no_dialog")),
    row("ifc_plan", r#"{"storey":0}"#, Code("no_dialog")),
    row("dialog_inspect", "{}", Code("no_dialog")),
    row("dialog_inspect", r#"{"dialog":"Options"}"#, Code("no_dialog")),
    row(
        "dialog_answer",
        r#"{"tag":"T","value":"x"}"#,
        Code("no_dialog"),
    ),
    row("dialog_answer", r#"{"value":"x"}"#, Code("invalid_request")),
    row("dialog_page", r#"{"page":"next"}"#, Code("no_dialog")),
    row("dialog_discard", "{}", Code("no_dialog")),
    row("dialog_cancel", "{}", Code("no_dialog")),
    row(
        "block_def_dialog",
        r#"{"value":"name=B"}"#,
        Code("no_dialog"),
    ),
    row(
        "wblock_dialog",
        r#"{"value":"source=block"}"#,
        Code("no_dialog"),
    ),
    row(
        "table_insert_dialog",
        r#"{"value":"rows=3"}"#,
        Code("no_dialog"),
    ),
    row(
        "table_style_dialog",
        r#"{"value":"close"}"#,
        Code("no_dialog"),
    ),
    row("table_style_dialog", "{}", Code("invalid_request")),
    row("attr_editor", r#"{"value":"ok"}"#, Code("no_dialog")),
    row("attman_dialog", r#"{"value":"block=B"}"#, Code("no_dialog")),
    row("plot_printer", r#"{"value":"pdf"}"#, Code("no_dialog")),
    row_then(
        "plot_printer",
        &["PLOT"],
        r#"{"value":"svg"}"#,
        WaitingInput,
        |app| app.plot_ui.plot_dialog.file_svg,
    ),
    row_then("plot_commit", &[], "{}", Code("no_dialog"), |app| {
        app.active_modal.is_none()
    }),
    // The command line.
    row_then(
        "command_submit",
        &[],
        r#"{"value":"LINE 0,0 10,0 "}"#,
        Completed,
        |app| entity_count(app) == 1,
    ),
    row("command_submit", r#"{"value":"NOSUCHCOMMAND"}"#, Failed),
    row_then("command_type", &[], r#"{"value":"LI"}"#, Completed, |app| {
        app.command_line.input == "LI"
    }),
    row_then("command_escape", &["LINE"], "{}", Completed, |app| {
        app.tabs[app.active_tab].active_cmd.is_none()
    }),
    row("table_cell_tab", r#"{"value":"prev"}"#, Completed),
    row("table_cell_tab", r#"{"value":"next"}"#, Completed),
    // Point clouds and palettes parse their value before anything else.
    row("pdf_layer_toggle", r#"{"value":"L"}"#, Completed),
    row("pdf_layer_toggle", "{}", Code("invalid_request")),
    row("pc_colormap", r#"{"value":"even"}"#, Completed),
    row(
        "pc_colormap",
        r#"{"value":"count=many"}"#,
        Code("invalid_value"),
    ),
    row(
        "pc_colormap",
        r#"{"value":"nosuchedit"}"#,
        Code("invalid_value"),
    ),
    row("pc_colormap", "{}", Code("invalid_request")),
    row("pc_section", r#"{"value":"preview=1"}"#, Completed),
    row(
        "pc_section",
        r#"{"value":"nosuchsetting=1"}"#,
        Code("invalid_value"),
    ),
    row("pc_section", "{}", Code("invalid_request")),
    row("pc_manager_toggle", r#"{"value":"1A:cloud"}"#, Completed),
    row("pc_manager_toggle", r#"{"value":"1A"}"#, Code("bad_value")),
    row(
        "pc_manager_toggle",
        r#"{"value":"XYZ:cloud"}"#,
        Code("bad_value"),
    ),
    row("pc_manager_toggle", "{}", Code("invalid_request")),
    row("pc_manager", r#"{"value":"expand"}"#, Completed),
    row("pc_manager", r#"{"value":"show_all"}"#, Completed),
    row("pc_manager", r#"{"value":"only"}"#, Completed),
    row("pc_manager", r#"{"value":"view=0"}"#, Completed),
    row("pc_manager", r#"{"value":"eye=1A"}"#, Completed),
    row("pc_manager", r#"{"value":"eye=XYZ"}"#, Code("invalid_value")),
    row("pc_manager", r#"{"value":"align=XYZ"}"#, Code("invalid_value")),
    row("pc_manager", r#"{"value":"view=x"}"#, Code("invalid_value")),
    row(
        "pc_manager",
        r#"{"value":"nosuchedit"}"#,
        Code("invalid_value"),
    ),
    row("pc_manager", "{}", Code("invalid_request")),
    row("count_palette", r#"{"value":"search=x"}"#, Completed),
    row(
        "count_palette",
        r#"{"value":"child=nope"}"#,
        Code("invalid_value"),
    ),
    row(
        "count_palette",
        r#"{"value":"nosuchedit"}"#,
        Code("invalid_value"),
    ),
    row("count_palette", "{}", Code("invalid_request")),
    row("blocks_palette", r#"{"value":"tab=recent"}"#, Completed),
    row(
        "blocks_palette",
        r#"{"value":"insert=recent:x"}"#,
        Code("invalid_value"),
    ),
    row(
        "blocks_palette",
        r#"{"value":"nosuchedit"}"#,
        Code("invalid_value"),
    ),
    row("blocks_palette", "{}", Code("invalid_request")),
    row("points_pallet", r#"{"value":"groups"}"#, Completed),
    row(
        "points_pallet",
        r#"{"value":"expand=x"}"#,
        Code("invalid_value"),
    ),
    row("points_pallet", "{}", Code("invalid_request")),
    row("attdef_dialog", r#"{"value":"tag=T"}"#, Completed),
    row(
        "attdef_dialog",
        r#"{"value":"nosuchfield"}"#,
        Code("invalid_value"),
    ),
    row("attdef_dialog", "{}", Code("invalid_request")),
    row(
        "field_dialog",
        r#"{"value":"named=5"}"#,
        Code("invalid_value"),
    ),
    row(
        "field_dialog",
        r#"{"value":"nosuchfield"}"#,
        Code("invalid_value"),
    ),
    row("field_dialog", "{}", Code("invalid_request")),
    row(
        "sheet_set",
        r#"{"value":"nosuchaction"}"#,
        Code("invalid_value"),
    ),
    row("sheet_set", "{}", Code("invalid_request")),
    // The ribbon.
    row("ribbon_tab", r#"{"value":"insert"}"#, Completed),
    row("ribbon_tab", r#"{"value":"nosuchtab"}"#, Code("no_tab")),
    row("ribbon_tab", "{}", Code("invalid_request")),
    row("ribbon_dropdown", r#"{"value":"x"}"#, Completed),
    row("ribbon_dropdown", "{}", Code("invalid_request")),
    row("plugin_dialog", r#"{"value":"submit"}"#, Code("no_dialog")),
    row("ribbon_press", r#"{"value":"draw/SHAPES"}"#, Completed),
    row("ribbon_press", r#"{"value":"draw/NOSUCH"}"#, Code("no_button")),
    row("ribbon_press", r#"{"value":"draw"}"#, Code("invalid_value")),
    row("ribbon_press", "{}", Code("invalid_request")),
    row("keytips", r#"{"value":"show"}"#, Completed),
    row("keytips", r#"{"value":"type:"}"#, Code("invalid_value")),
    row(
        "keytips",
        r#"{"value":"nosuchinput"}"#,
        Code("invalid_value"),
    ),
    row("keytips", "{}", Code("invalid_request")),
    // The Customize window opens on the menu, the ribbon's panels or a
    // toolbar.
    row("context_menu_customize", "{}", WaitingInput),
    row("customize_ribbon", "{}", WaitingInput),
    row("customize_toolbar", r#"{"value":"TB_Draw"}"#, WaitingInput),
    row("customize_toolbar", r#"{"value":"nosuchtoolbar"}"#, Code("no_toolbar")),
    row("customize_toolbar", "{}", Code("invalid_request")),
    // The customization files, as XML.
    row("cui_set", r#"{"value":"<nope"}"#, Code("invalid_value")),
    row("cui_set", "{}", Code("invalid_request")),
    // Plugins. With no release tag picked, Install does nothing.
    row("plugin_install", r#"{"value":"owner/repo"}"#, Completed),
    row("plugin_install", "{}", Code("invalid_request")),
    row_then(
        "plugin_search",
        &[],
        r#"{"value":"grid"}"#,
        Completed,
        |app| app.plugins.plugin_search_input == "grid",
    ),
    row("plugin_search", "{}", Code("invalid_request")),
    // The next PDF import picker's answer is held for the whole process,
    // so a row with a value would reach other tests.
    row("pdf_import_pick", "{}", Code("invalid_request")),
    // Layouts.
    row_then(
        "layout_switch",
        &[],
        r#"{"value":"Layout1"}"#,
        Completed,
        |app| current_layout(app) == "Layout1",
    ),
    row_then(
        "layout_switch",
        &[],
        r#"{"value":"layout1"}"#,
        Completed,
        |app| current_layout(app) == "Layout1",
    ),
    row_then(
        "layout_switch",
        &[],
        r#"{"value":"NoSuchLayout"}"#,
        Code("layout_missing"),
        |app| current_layout(app) == "Model",
    ),
    row("layout_switch", "{}", Code("invalid_request")),
    // The document and the status bar.
    row_then("close_document", &[], "{}", Completed, |app| {
        app.tabs.iter().all(|tab| tab.is_start)
    }),
    row_then("toggle_properties", &[], "{}", Completed, |app| {
        let properties = crate::ui::dock::PanelId::Properties;
        // Docked, it tucks into its edge icon rather than closing (#5530).
        app.dock_panel_on_screen(properties) != fresh().dock_panel_on_screen(properties)
    }),
    row_then("toggle_layers", &[], "{}", Completed, |app| {
        app.panels_shown.show_layers != fresh().panels_shown.show_layers
    }),
    row_then("toggle_grid", &[], "{}", Completed, |app| {
        app.panels_shown.show_grid != fresh().panels_shown.show_grid
    }),
    row_then("toggle_snap", &[], "{}", Completed, |app| {
        app.snapper.snap_enabled != fresh().snapper.snap_enabled
    }),
    row_then("drafting_settings", &[], "{}", WaitingInput, |app| {
        app.active_modal == Some(crate::app::ModalKind::DraftingSettings)
    }),
    row_then("toggle_ortho", &[], "{}", Completed, |app| {
        app.drafting_settings.ortho_mode != fresh().drafting_settings.ortho_mode
    }),
    row("drafting_settings", "{}", WaitingInput),
    // Editors that are not open.
    row("grip_menu_pick", r#"{"value":"0"}"#, Code("menu_closed")),
    row("mtext_insert", r#"{"value":"x"}"#, Code("editor_closed")),
    row("mtext_commit", "{}", Completed),
    row("mtext_cancel", "{}", Completed),
    row("text_input", r#"{"value":"x"}"#, Completed),
    row("text_input", "{}", Code("invalid_request")),
    row("text_commit", "{}", Completed),
    // The viewport.
    row("pointer_move", r#"{"x":1,"y":1}"#, Completed),
    row(
        "pointer_move",
        r#"{"x":-1,"y":1}"#,
        Code("outside_viewport"),
    ),
    row(
        "pointer_move",
        r#"{"x":1,"y":601}"#,
        Code("outside_viewport"),
    ),
    row("pointer_move", r#"{"x":"1","y":1}"#, Code("invalid_point")),
    row("pointer_move", r#"{"x":1}"#, Code("invalid_point")),
    row("pointer_press", r#"{"x":1,"y":1}"#, Completed),
    row("pointer_press", "{}", Code("invalid_point")),
    row("pointer_release", r#"{"x":1,"y":1}"#, Completed),
    row("pointer_release", "{}", Code("invalid_point")),
    row("pointer_right_press", r#"{"x":1,"y":1}"#, Completed),
    row("pointer_right_press", "{}", Code("invalid_point")),
    row("pointer_right_release", r#"{"x":1,"y":1}"#, Completed),
    row("pointer_right_release", "{}", Code("invalid_point")),
    row("view_home", "{}", Completed),
    row_then("zoom_extents", LINE, "{}", Completed, |app| {
        entity_count(app) == 1
    }),
    row_then("undo", LINE, "{}", Completed, |app| entity_count(app) == 0),
    row_then(
        "redo",
        &["LINE 0,0 10,0 ", "UNDO 1"],
        "{}",
        Completed,
        |app| entity_count(app) == 1,
    ),
    // Layers.
    row_then("layer_visible", &[], r#"{"layer":"0"}"#, Completed, |app| {
        layer_zero(app)["off"] == true
    }),
    row_then("layer_locked", &[], r#"{"layer":"0"}"#, Completed, |app| {
        layer_zero(app)["locked"] == true
    }),
    row("layer_frozen", r#"{"layer":"0"}"#, Completed),
    row("layer_current", r#"{"layer":"0"}"#, Completed),
    row(
        "layer_visible",
        r#"{"layer":"NoSuchLayer"}"#,
        Code("unknown_layer"),
    ),
    row(
        "layer_locked",
        r#"{"layer":"NoSuchLayer"}"#,
        Code("unknown_layer"),
    ),
    row(
        "layer_frozen",
        r#"{"layer":"NoSuchLayer"}"#,
        Code("unknown_layer"),
    ),
    row(
        "layer_current",
        r#"{"layer":"NoSuchLayer"}"#,
        Code("unknown_layer"),
    ),
    row("layer_visible", "{}", Code("invalid_request")),
];

/// Sends `row` to a new drawing and says how the answer differs from it.
fn run_row(row: &Row) -> Option<String> {
    let mut app = fresh();
    for cmd in row.setup {
        let ran = request(&mut app, json!({"op":"run","cmd":cmd}));
        assert_eq!(ran["ok"], true, "{} setup {cmd}: {ran}", row.name);
    }
    let mut req: Value = serde_json::from_str(row.args).unwrap();
    req["op"] = json!("action");
    req["name"] = json!(row.name);
    let reply = request(&mut app, req);
    let answered = match row.want {
        Completed => reply["status"] == "completed",
        WaitingInput => reply["ok"] == true && reply["status"] == "waiting_input",
        Failed => reply["status"] == "failed" && reply["code"].is_null(),
        Code(code) => reply["code"] == code,
    };
    if !answered {
        let got = json!({"status":reply["status"],"code":reply["code"],"error":reply["error"]});
        return Some(format!(
            "{} {}: want {:?}, got {got}",
            row.name, row.args, row.want
        ));
    }
    let changed = row.then.is_none_or(|then| then(&mut app));
    // Whether key tips show is one switch for the process: left on, they take
    // the keys a later test types.
    app.ribbon.hide_keytips();
    (!changed).then(|| {
        format!(
            "{} {}: the action did not change what it should",
            row.name, row.args
        )
    })
}

#[test]
fn every_listed_action_has_a_row() {
    let listed: std::collections::BTreeSet<_> = super::actions::NAMES.iter().copied().collect();
    let rows: std::collections::BTreeSet<_> = ROWS.iter().map(|row| row.name).collect();
    assert_eq!(
        listed.len(),
        super::actions::NAMES.len(),
        "an action is listed twice"
    );
    assert_eq!(
        listed.difference(&rows).collect::<Vec<_>>(),
        Vec::<&&str>::new(),
        "listed actions with no row"
    );
    assert_eq!(
        rows.difference(&listed).collect::<Vec<_>>(),
        Vec::<&&str>::new(),
        "rows for actions that are not listed"
    );
}

/// In parts, which run at the same time: each row gets an application.
#[rstest::rstest]
fn every_action_answers_as_its_rows_say(#[values(0, 1, 2, 3)] part: usize) {
    let failures: Vec<String> = ROWS.iter().skip(part).step_by(4).filter_map(run_row).collect();
    assert!(
        failures.is_empty(),
        "{} of {} rows:\n{}",
        failures.len(),
        ROWS.len(),
        failures.join("\n")
    );
}

#[test]
fn an_unknown_action_is_refused() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let reply = request(&mut app, json!({"op":"action","name":"no_such_action"}));
    assert_eq!(reply["code"], "unknown_action", "{reply}");
}

/// The MCP server warns that a field it does not know is ignored, and refuses
/// it in managed mode. So it has to know every field that an action reads.
#[test]
fn the_mcp_server_knows_the_fields_of_every_action() {
    // The fields that need an open dialog, which no row has.
    const MORE: &[(&str, &str)] = &[
        ("customize_toolbar", r#"{"value":"DRAW","item":2}"#),
        (
            "ifc_plan",
            r#"{"storey":"Level 1","height":"3'","depth":1.5,"output":"block","layers":"object","placement":"xy","x":1,"y":"2","rotation":"45","dragging":true}"#,
        ),
        (
            "ifc_plan",
            r#"{"view_kind":"section","angle":90,"reversed":true}"#,
        ),
    ];
    let rows = ROWS.iter().map(|row| (row.name, row.args));
    for (name, args) in rows.chain(MORE.iter().copied()) {
        let mut req: Value = serde_json::from_str(args).unwrap();
        req["op"] = json!("action");
        req["name"] = json!(name);
        req["request_id"] = json!("r");
        // A row can have a value of the wrong type on purpose.
        if let Ok(checked) = crate::mcp_ops::validate_request(&req, false) {
            assert!(
                checked.warnings.is_empty(),
                "{name} {args}: {:?}",
                checked.warnings
            );
        } else {
            assert!(args.contains(r#""x":"#), "{name} {args} is refused");
        }
    }
}

/// The output schema of `ocs_read` requires `ok`; without it a strict client
/// drops the reply.
#[test]
fn the_keytips_read_says_ok() {
    let mut app = fresh();
    for (shown, active) in [("hide", false), ("show", true)] {
        request(
            &mut app,
            json!({"op":"action","name":"keytips","value":shown}),
        );
        for detail in ["summary", "full"] {
            let reply = request(&mut app, json!({"op":"keytips","detail":detail}));
            assert_eq!(reply["ok"], true, "{shown} {detail}: {reply}");
            assert_eq!(reply["active"], active, "{shown} {detail}");
        }
    }
    app.ribbon.hide_keytips();
}
