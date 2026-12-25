//! Stage S07: the declared commands' placements — the ribbon tab the host
//! synthesizes, the context-menu entries, the `applies_to` enablement and
//! the `plugincommand:` run route. The synthesis and the merge are tested
//! in the contract crate; these tests walk the host paths over the test
//! stand-in declarations.

use super::*;

/// Declarations with the placement keys: a HostOp command bound to a
/// ribbon button and the context menu, applying to `cogo_point`; a read
/// command that takes no arguments, same kinds; and a universal Command
/// kind bound to the context menu.
const TEST_BINDING_DECLARATIONS: &str = concat!(
    r#"{"capabilities":["entity.write.cogo_point@1","ui.ribbon@1","ui.quad@1"],"#,
    r#""commands":["#,
    r#"{ "id": "test.make_point", "title": "Make point", "kind": "HostOp","#,
    r#""op": "entity.create@1","#,
    r#""input_schema": { "type": "object","#,
    r#""properties": { "kind": { "type": "string" }, "params": "#,
    r#"{ "type": "object" } }, "required": ["kind"], "#,
    r#""additionalProperties": false }, "#,
    r#""undo_label": "Plugin point","#,
    r#""applies_to": ["cogo_point"],"#,
    r#""ribbon": { "tab": "Bürgerbauten", "group": "Prüfung", "size": "large" },"#,
    r#""quad": true },"#,
    r#"{ "id": "test.count", "title": "Count", "kind": "HostOp","#,
    r#""op": "ops.catalog@1", "input_schema": { "type": "object" }, "#,
    r#""undo_label": "Count","#,
    r#""applies_to": ["cogo_point"], "#,
    r#""ribbon": { "tab": "Bürgerbauten", "group": "Prüfung" }, "#,
    r#""quad": true },"#,
    r#"{ "id": "test.adjust", "title": "Ädjust", "kind": "Command","#,
    r#""undo_label": "Adjust", "quad": true } ]}"#,
);

/// Parses the binding declarations the way a spawn does and synthesizes
/// the declared tab the way a load does.
fn installed_tab() -> ocs_plugin_api::ribbon::owned::SharedCadModule {
    let json =
        serde_json::from_str::<serde_json::Value>(TEST_BINDING_DECLARATIONS).unwrap();
    let (commands, problems) =
        ocs_plugin_api::ops::parse_declared_commands(
            &json,
            &ocs_plugin_api::ops::DeclaredCommandGate::host(
                ocs_plugin_api::manifest::API_VERSION,
                &|id| crate::plugin::kinds::find_kind(id).is_some(),
                &crate::plugin::kinds::recipe_field_fact,
            ),
        );
    assert!(problems.is_empty(), "{problems:?}");
    let (title, groups) = ocs_plugin_api::ribbon::owned::declared_commands_tab(
        "test.commands.plugin",
        &commands,
    )
    .expect("the declarations bind a ribbon button");
    ocs_plugin_api::ribbon::owned::to_shared_module(
        "test.commands.plugin::declared_commands".to_owned(),
        title,
        groups,
    )
}

/// The declared commands' quad entries join the quad feed behind the
/// registered panels, with the applies_to kinds as the panel's filter
/// keys and the `plugincommand:` scheme as the items' dispatch.
#[test]
fn declared_quad_entries_join_the_quad_feed_with_their_kinds() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_BINDING_DECLARATIONS,
    );
    let disabled = rustc_hash::FxHashSet::default();
    let panels = crate::app::plugin_host::plugin_quad_panels(&disabled);
    let panel = panels
        .iter()
        .find(|panel| panel.id == "plugin_decl:test.commands.plugin")
        .expect("the declared commands' panel");
    let ids: Vec<&str> = panel
        .items
        .iter()
        .map(|item| item.command.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "plugincommand:test.commands.plugin:test.make_point",
            "plugincommand:test.commands.plugin:test.count",
            "plugincommand:test.commands.plugin:test.adjust",
        ]
    );
    assert_eq!(panel.applies_to, vec!["cogo_point"]);
    // The label is the plugin's manifest name, the item's the title.
    assert_eq!(panel.items[0].label, "Make point");
}

/// The quad target carries the selection's kinds beside the type names, so
/// the model's own filter matches a declared command's applies_to kinds.
#[test]
fn the_quad_selection_target_carries_the_selections_kinds() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let handle = {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            None,
            document::types::Vector3::new(1.0, 2.0, 3.0),
            None,
            None,
            None,
        )
        .expect("the test point is created")
    };
    // Unselected: no kind keys anywhere.
    let target = app.quad_selection_target();
    match &target {
        crate::ui::popup::quad_menu::QuadTarget::None => {}
        other => {
            let crate::ui::popup::quad_menu::QuadTarget::Selection { type_keys, .. } = other
            else {
                panic!("a selection target, got {other:?}")
            };
            assert!(!type_keys.iter().any(|key| key == "cogo_point"), "{type_keys:?}");
        }
    }
    app.tabs[0].scene.select_entity(handle, true);
    let target = app.quad_selection_target();
    let crate::ui::popup::quad_menu::QuadTarget::Selection { type_keys, .. } = &target else {
        panic!("a selection target");
    };
    assert!(
        type_keys.iter().any(|key| key == "cogo_point"),
        "{type_keys:?}"
    );
    // The model's own matching does the work: the declared commands'
    // panel filter accepts the target now and refused the bare types
    // before.
    assert!(target.matches_applies(&["cogo_point".to_owned()]));
    assert!(!target.matches_applies(&["tin_surface".to_owned()]));
}

/// The run route: the `plugincommand:` scheme runs a declared HostOp with
/// no arguments — but only where the command applies. Without a selection
/// of the declared kinds the run is refused with the reason before any
/// argument gate; with one it runs under the declaring plugin's identity,
/// where a schema that needs arguments answers with its per-field reasons
/// and a schema that takes none applies.
#[test]
fn the_plugincommand_route_runs_only_where_the_command_applies() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_BINDING_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let scheme = "plugincommand:test.commands.plugin:test.make_point";
    // Without a selection of the kinds: refused with the reason, nothing
    // created, the argument gate never reached.
    app.automation_op(&format!(r#"{{"op":"run","cmd":"{scheme}"}}"#));
    let output = app.command_line.history.last().unwrap().text.clone();
    assert!(output.contains("does not apply to the current selection"), "{output}");
    assert!(output.contains("cogo_point"), "{output}");
    {
        let host = HostSession::new(&mut app, 0);
        assert_eq!(document::classes::aec::civil::cogo_points(host.document()).len(), 0);
    }

    // A selection of the declared kind: the run reaches the op — the
    // command's schema refuses the empty arguments with its field path,
    // and no point is created.
    let handle = {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            None,
            document::types::Vector3::new(1.0, 2.0, 3.0),
            None,
            None,
            None,
        )
        .expect("the test point is created")
    };
    app.tabs[0].scene.select_entity(handle, true);
    app.automation_op(&format!(r#"{{"op":"run","cmd":"{scheme}"}}"#));
    let output = app.command_line.history.last().unwrap().text.clone();
    assert!(output.contains("/kind"), "{output}");
    {
        let host = HostSession::new(&mut app, 0);
        assert_eq!(document::classes::aec::civil::cogo_points(host.document()).len(), 1);
    }

    // A command whose schema takes no arguments applies: the read runs and
    // the route reports nothing.
    let lines_before = app.command_line.history.len();
    app.automation_op(
        r#"{"op":"run","cmd":"plugincommand:test.commands.plugin:test.count"}"#,
    );
    assert!(
        !app.command_line.history.iter().skip(lines_before).any(|entry| entry.text.contains("INVALID")),
        "{:?}",
        app.command_line.history.iter().skip(lines_before).map(|entry| &entry.text).collect::<Vec<_>>()
    );
}
/// A malformed scheme and an unknown command answer like unknown commands,
/// each with its own reason.
#[test]
fn the_plugincommand_route_answers_unknown_like_unknown() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_BINDING_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    for bad in [
        "plugincommand:test.commands.plugin:",
        "plugincommand::test.make_point",
        "plugincommand:test.commands.plugin:test.nothere",
    ] {
        app.automation_op(&format!(r#"{{"op":"run","cmd":"{bad}"}}"#));
        let output = app.command_line.history.last().unwrap().text.clone();
        assert!(output.contains("Unknown command"), "{bad}: {output}");
    }
}

/// A `Command` kind's placement hands over to the ordinary dispatch: the
/// route resolves the command, applies its kinds, then dispatches the
/// command id itself — which, without a live plugin process, ends in the
/// dispatcher's own unknown-command answer for that id.
#[test]
fn the_plugincommand_route_hands_a_command_kind_to_the_dispatch() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_BINDING_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let scheme = "plugincommand:test.commands.plugin:test.adjust";
    app.automation_op(&format!(r#"{{"op":"run","cmd":"{scheme}"}}"#));
    let output = app.command_line.history.last().unwrap().text.clone();
    // The hand-off happened: the dispatcher answers the BARE command id,
    // not the scheme.
    assert!(output.contains("Unknown command: test.adjust"), "{output}");
}

/// Declarations whose command id carries a multi-byte letter, so the
/// typed route's case folding has to reach it.
const MULTIBYTE_DECLARATIONS: &str = concat!(
    r#"{"commands":["#,
    r#"{ "id": "test.café", "title": "Café", "kind": "Command","#,
    r#""undo_label": "Café" } ]}"#,
);

/// A multi-byte command id resolves in any letter case: the route
/// compares the uppercase forms of the whole ids, the way the parse
/// refuses a repeated id — a typed `TEST.CAFÉ` (the command line
/// uppercases the verb whole) reaches the declared `test.café` like the
/// lower-case typing does, and both hand the bare declared id to the
/// dispatch.
#[test]
fn the_plugincommand_route_resolves_a_multibyte_id_in_any_letter_case() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        MULTIBYTE_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    for scheme in [
        "plugincommand:test.commands.plugin:test.café",
        "plugincommand:TEST.COMMANDS.PLUGIN:TEST.CAFÉ",
    ] {
        app.automation_op(&format!(r#"{{"op":"run","cmd":"{scheme}"}}"#));
        let output = app.command_line.history.last().unwrap().text.clone();
        // The route resolved the pair and handed the command to the
        // dispatch: the answer names the bare DECLARED id, not the scheme.
        assert!(output.contains("Unknown command: test.café"), "{scheme}: {output}");
    }
}

/// The enablement: a declared command with kinds is enabled exactly while
/// the selection carries one of them, through the ribbon's tool state; a
/// universal command is never touched.
#[test]
fn declared_ribbon_buttons_follow_the_selections_kinds() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_BINDING_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = installed_tab();
    app.ribbon
        .set_modules(vec![Box::new(tab) as Box<dyn ocs_plugin_api::CadModule>]);
    let tool_id = "plugincommand:test.commands.plugin:test.make_point";
    // No selection: disabled.
    crate::plugin::bindings::refresh_declared_command_tools(&app);
    assert!(!crate::ui::ribbon::tool_enabled(tool_id));
    // A selected point of the kind: enabled.
    let handle = {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            None,
            document::types::Vector3::new(1.0, 2.0, 3.0),
            None,
            None,
            None,
        )
        .expect("the test point is created")
    };
    app.tabs[0].scene.select_entity(handle, true);
    crate::plugin::bindings::refresh_declared_command_tools(&app);
    assert!(crate::ui::ribbon::tool_enabled(tool_id));
    // Another kind selected: disabled again.
    app.tabs[0].scene.session.selection_set.selected.clear();
    app.tabs[0].scene.session.selection_set.selected_order.clear();
    crate::plugin::bindings::refresh_declared_command_tools(&app);
    assert!(!crate::ui::ribbon::tool_enabled(tool_id));
}

/// The bridge run checks the same kinds: a `plugin_command` whose command
/// declares kinds is refused off-selection and applies on-selection.
#[test]
fn the_bridge_run_checks_the_applies_to_kinds() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_BINDING_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","args":{"kind":"cogo_point","#,
        r#""params":{"/civil/position":[10,20,30]}}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("does not apply to the current selection"), "{error}");

    let handle = {
        let doc = &mut app.tabs[0].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            None,
            document::types::Vector3::new(1.0, 2.0, 3.0),
            None,
            None,
            None,
        )
        .expect("the test point is created")
    };
    app.tabs[0].scene.select_entity(handle, true);
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","args":{"kind":"cogo_point","#,
        r#""params":{"/civil/position":[40,50,60]}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
}

/// Declarations without the stage keys list commands whose reads stay in
/// the shape the earlier stage pinned: empty applies_to, no bindings.
#[test]
fn commands_without_the_stage_keys_read_unchanged() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let result = app.automation_op(
        r#"{"op":"plugin_commands","plugin_id":"test.commands.plugin"}"#,
    );
    assert_eq!(result["ok"], true, "{result}");
    let commands = result["commands"].as_array().expect("the list");
    assert_eq!(commands.len(), 2);
    for command in commands {
        assert_eq!(command["applies_to"], serde_json::json!([]));
        assert_eq!(command["ribbon"], serde_json::Value::Null);
        assert_eq!(command["quad"], serde_json::json!(false));
    }
    let disabled = rustc_hash::FxHashSet::default();
    let panels = crate::app::plugin_host::plugin_quad_panels(&disabled);
    assert!(
        !panels.iter().any(|panel| panel.id == "plugin_decl:test.commands.plugin"),
        "no quad entry without the quad key"
    );
    // The disabled plugin's entries drop out with its other panels.
    let _declared2 = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_BINDING_DECLARATIONS,
    );
    let mut disabled = rustc_hash::FxHashSet::default();
    disabled.insert("test.commands.plugin".to_owned());
    let panels = crate::app::plugin_host::plugin_quad_panels(&disabled);
    assert!(
        !panels.iter().any(|panel| panel.id == "plugin_decl:test.commands.plugin"),
        "a disabled plugin's declared entries drop out"
    );
}
