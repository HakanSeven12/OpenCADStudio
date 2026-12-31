//! Declared commands, listed and run through op requests.

use super::*;

/// The read `ops.commands@1` answers over the IPC frame with the calling
/// plugin's own declared commands; a plugin whose declarations carry none
/// is answered with an empty list.
#[test]
fn op_invoke_commands_read_answers_the_declared_commands() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpItemOutcome, OpRequest};
    let _plain = crate::plugin::writes::install_test_declarations(
        "test.commands.plain",
        r#"{"capabilities":[]}"#,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, plugin_id: &str| {
        let request = OpRequest::new(31, ocs_plugin_api::ops::OP_COMMANDS, 1, "{}".to_owned());
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            plugin_id,
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let PluginResponse::OpResult(response) = answer(&mut host, "test.commands.plain") else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the read applies its item");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["plugin"], "test.commands.plain");
    assert_eq!(summary["commands"].as_array().map(Vec::len), Some(0));

    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let PluginResponse::OpResult(response) = answer(&mut host, "test.commands.plugin") else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the read applies its item");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    let ids: Vec<&str> = summary["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|command| command["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["test.make_point", "test.adjust"]);
    assert_eq!(summary["commands"][0]["kind"], "HostOp");
    assert_eq!(summary["commands"][0]["op"], "entity.create@1");
    assert_eq!(summary["commands"][1]["kind"], "Command");
    assert!(summary["commands"][1]["op"].is_null());
}

/// The bridge read `plugin_commands` lists the declared commands of every
/// loaded plugin with plugin id, command id, title, kind, op, the argument
/// schema as declared and the undo label — enough to run the command with
/// correct arguments.
#[test]
fn op_invoke_plugin_commands_bridge_lists_declared_commands() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let listed = app.automation_op(r#"{"op":"plugin_commands"}"#);
    assert_eq!(listed["ok"], true);
    let commands = listed["commands"].as_array().expect("commands is a list");
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0]["plugin"], "test.commands.plugin");
    assert_eq!(commands[0]["id"], "test.make_point");
    assert_eq!(commands[0]["title"], "Make point");
    assert_eq!(commands[0]["kind"], "HostOp");
    assert_eq!(commands[0]["op"], "entity.create@1");
    assert_eq!(
        commands[0]["undo_label"], "Plugin point",
        "the undo label a bridge run opens the step with"
    );
    let schema = &commands[0]["input_schema"];
    assert_eq!(schema["type"], "object", "the schema as declared");
    assert!(schema["properties"]["kind"].is_object(), "{schema}");
    assert_eq!(commands[1]["id"], "test.adjust");
    assert_eq!(commands[1]["kind"], "Command");
    assert!(commands[1]["op"].is_null());
    assert!(commands[1]["input_schema"].is_null());
    assert_eq!(commands[1]["undo_label"], "Adjust");
}

/// A plugin the user turned off contributes no commands to the bridge read
/// `plugin_commands`, though its declarations stand.
#[test]
fn op_invoke_plugin_commands_bridge_skips_a_disabled_plugin() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.plugin_ui
        .disabled_plugins
        .insert("test.commands.plugin".to_owned());
    let listed = app.automation_op(r#"{"op":"plugin_commands"}"#);
    assert_eq!(listed["ok"], true);
    let commands = listed["commands"].as_array().expect("commands is a list");
    assert!(
        commands
            .iter()
            .all(|command| command["plugin"] != "test.commands.plugin"),
        "{commands:?}"
    );
    // Without the disablement the same declarations are listed, so the
    // empty answer comes from the switch and not the declarations.
    app.plugin_ui.disabled_plugins.clear();
    let listed = app.automation_op(r#"{"op":"plugin_commands"}"#);
    let commands = listed["commands"].as_array().expect("commands is a list");
    assert!(
        commands
            .iter()
            .any(|command| command["plugin"] == "test.commands.plugin"),
        "{commands:?}"
    );
}

/// The bridge runs a declared `HostOp` command under the declaring plugin's
/// identity: the create op applies inside one undo step named by the
/// command's undo label, and the point is really in the drawing.
#[test]
fn op_invoke_plugin_command_runs_a_declared_hostop_under_the_plugins_identity() {
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[10,20,30],"#,
        r#""/civil/description":"flag"}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["plugin"], "test.commands.plugin");
    assert_eq!(result["command"], "test.make_point");
    assert_eq!(result["op"], "entity.create@1");
    assert_eq!(result["results"][0]["outcome"], "applied");
    assert_eq!(result["undo_step"]["label"], "Plugin point");
    {
        let host = HostSession::new(&mut app, 0);
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert_eq!(points.len(), 1, "{result}");
        assert_eq!(
            (points[0].position.x, points[0].position.y, points[0].position.z),
            (10.0, 20.0, 30.0)
        );
    }
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "exactly one undo step, named by the command"
    );
}

/// A plugin whose declarations lack the kind's write capability is
/// refused: the command runs under its identity, and the create op checks
/// it there.
#[test]
fn op_invoke_plugin_command_refuses_a_caller_without_the_capability() {
    let _limited = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        concat!(
            r#"{"capabilities":["entity.write.tin_surface@1"],"#,
            r#""commands":["#,
            r#"{ "id": "test.make_point", "title": "Make point", "kind": "HostOp","#,
            r#""op": "entity.create@1", "input_schema": { "type": "object" },"#,
            r#""undo_label": "Plugin point" } ]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","args":{"kind":"cogo_point"}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    assert_eq!(result["results"][0]["code"], "WriteNotAllowed", "{result}");
}

/// Arguments outside the command's schema are refused before the op runs,
/// with per-field paths.
#[test]
fn op_invoke_plugin_command_refuses_invalid_arguments_per_field() {
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","args":{"params":{}}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("test.make_point"), "{error}");
    assert!(error.contains("/kind"), "{error}");
    // A command that declares no schema of its own (a Command kind's) never
    // reaches this gate — it is refused at the kind check below instead.
}

/// A `Command` kind cannot run through the bridge: the plugin carries it
/// out itself, and the refusal names the route that already works.
#[test]
fn op_invoke_plugin_command_refuses_a_command_kind_with_the_route() {
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.adjust","args":{}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("Command kind"), "{error}");
    assert!(error.contains(r#""op":"run""#), "{error}");
    assert!(error.contains("test.adjust"), "{error}");
    // An unknown command is refused too, pointing at the list.
    let unknown = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.nothere","args":{}}"#,
    ));
    assert_eq!(unknown["ok"], false);
    let error = unknown["error"].as_str().expect("the refusal names it");
    assert!(error.contains("declares no command"), "{error}");
    assert!(error.contains("plugin_commands"), "{error}");
}

/// The bridge run refuses a plugin the user turned off, the way the list
/// read hides it and `plugin_call` refuses it: the answer names the plugin
/// and the switch. Without the switch the same command runs.
#[test]
fn op_invoke_plugin_command_refuses_a_disabled_plugin() {
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.plugin_ui
        .disabled_plugins
        .insert("test.commands.plugin".to_owned());
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[1,2,3],"#,
        r#""/civil/description":"flag"}}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("disabled"), "{error}");
    assert!(error.contains("test.commands.plugin"), "{error}");
    // Without the switch the same request runs: the refusal comes from the
    // switch and not the declarations.
    app.plugin_ui.disabled_plugins.clear();
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[1,2,3],"#,
        r#""/civil/description":"flag"}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
}

/// The bridge run refuses a plugin whose process is not there, the way the
/// list read and `plugin_call` refuse it: the answer names the plugin and
/// the state. A test has no processes; a plugin id with no declarations
/// installed stands in for the process that is gone, and the installed
/// declarations stand in for a live one.
#[test]
fn op_invoke_plugin_command_refuses_a_plugin_that_is_not_running() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.gone","#,
        r#""command":"test.make_point","args":{"kind":"cogo_point"}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("not running"), "{error}");
    assert!(error.contains("test.commands.gone"), "{error}");
    // With a live process — the installed declarations stand in for one —
    // the run gets past the liveness gate, and the unknown command id is
    // what the refusal names there.
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.gone",
        TEST_COMMAND_DECLARATIONS,
    );
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.gone","#,
        r#""command":"test.nothere","args":{}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("declares no command"), "{error}");
}

/// The bounded-schema limits agree at both ends: the same schema pushed to
/// each boundary is judged the same by the contract crate's parse of
/// declared commands (the load-time decision) and by the host's limit
/// check (the run-time decision, the function the command run reuses).
#[test]
fn declared_schema_limits_agree_between_the_load_parse_and_the_run_check() {
    use ocs_plugin_api::ops::{
        MAX_COMMAND_SCHEMA_NODES, MAX_COMMAND_SCHEMA_PATTERN_CHARS, parse_declared_commands,
    };
    let declarations_of = |schema: &serde_json::Value| {
        serde_json::json!({
            "capabilities": [],
            "commands": [ { "id": "test.bounded", "title": "Bounded",
                "kind": "HostOp", "op": "entity.create@1",
                "input_schema": schema, "undo_label": "Bounded" } ]
        })
    };
    // The two decisions for one schema: the load parse keeps or drops the
    // command, the host's limit check passes or refuses the schema.
    let decisions = |schema: &serde_json::Value| {
        let (commands, problems) = parse_declared_commands(
            &declarations_of(schema),
            &gate_only(),
        );
        let load = if commands.len() == 1 {
            assert!(problems.is_empty(), "{problems:?}");
            true
        } else {
            assert!(commands.is_empty());
            assert!(
                problems[0].contains("outside the declared limits"),
                "{problems:?}"
            );
            false
        };
        (
            load,
            crate::plugin::record_schemas::schema_within_limits(schema).is_ok(),
        )
    };
    // Exactly the node limit and one over it: a root object with
    // `properties` of 4,999 one-keyword property schemas is 10,000 nodes
    // (the root, the properties object, and two per property); one scalar
    // pad member over that is 10,001.
    let node_schema = |extra_pad: bool| {
        let mut properties = serde_json::Map::new();
        for index in 0..(MAX_COMMAND_SCHEMA_NODES - 2) / 2 {
            properties.insert(
                format!("k{index}"),
                serde_json::json!({ "type": "string" }),
            );
        }
        let mut schema = serde_json::json!({ "properties": properties });
        if extra_pad {
            schema["pad"] = serde_json::Value::Null;
        }
        schema
    };
    assert_eq!(
        decisions(&node_schema(false)),
        (true, true),
        "exactly the node limit"
    );
    assert_eq!(
        decisions(&node_schema(true)),
        (false, false),
        "one node over"
    );
    // Exactly the depth limit and one over it: each `items` wrapper adds
    // one level, and the deepest node of `nested(d)` sits at depth d + 2.
    let nested = |depth: usize| {
        let mut schema = serde_json::json!({ "type": "string" });
        for _ in 0..depth {
            schema = serde_json::json!({ "items": schema });
        }
        schema
    };
    assert_eq!(
        decisions(&nested(30)),
        (true, true),
        "exactly the depth limit"
    );
    assert_eq!(decisions(&nested(31)), (false, false), "one level over");
    // A pattern of exactly the pattern-character limit and one over it —
    // counted in characters, with two-byte letters.
    let pattern_schema = |chars: usize| {
        serde_json::json!({ "properties": { "p": { "pattern": "ä".repeat(chars) } } })
    };
    assert_eq!(
        decisions(&pattern_schema(MAX_COMMAND_SCHEMA_PATTERN_CHARS)),
        (true, true),
        "exactly the pattern limit"
    );
    assert_eq!(
        decisions(&pattern_schema(MAX_COMMAND_SCHEMA_PATTERN_CHARS + 1)),
        (false, false),
        "one character over"
    );
}

/// A parse gate that serves every kind, beside no field catalog: the
/// S07-shaped parse the older tests use.
fn gate_only() -> ocs_plugin_api::ops::DeclaredCommandGate<'static> {
    let known: &'static (dyn Fn(&str) -> bool + Send + Sync) = &|_: &str| true;
    ocs_plugin_api::ops::DeclaredCommandGate::kinds_only(ocs_plugin_api::manifest::API_VERSION, known)
}

/// Declared commands whose text carries `é`, `ä` and an emoji: the same
/// declarations stand in for a parsed process at every leg (the load
/// parse, the bridge list, the bridge run).
const TEST_MULTIBYTE_DECLARATIONS: &str = concat!(
    r#"{"capabilities":["entity.write.cogo_point@1"],"#,
    r#""commands":["#,
    r#"{ "id": "tëst.maké_pöint-📌", "title": "Maké pöint ä 📌", "kind": "HostOp","#,
    r#""op": "entity.create@1","#,
    r#""input_schema": { "type": "object","#,
    r#""properties": { "kind": { "type": "string" }, "params": "#,
    r#"{ "type": "object" } }, "required": ["kind"], "#,
    r#""additionalProperties": false }, "#,
    r#""undo_label": "Prüfpunkt é 📌" } ]}"#,
);

/// The declaration parse keeps multi-byte text exactly — id, title and
/// undo label — and the id length limit counts characters, not bytes: a
/// multi-byte id of exactly [`MAX_OP_ID_LEN`] characters is kept and one
/// character over is dropped.
#[test]
fn declared_command_parse_keeps_multi_byte_text_and_counts_characters() {
    use ocs_plugin_api::ops::{MAX_OP_ID_LEN, parse_declared_commands};
    let (commands, problems) = parse_declared_commands(
        &serde_json::from_str::<serde_json::Value>(TEST_MULTIBYTE_DECLARATIONS).unwrap(),
        &gate_only(),
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].id, "tëst.maké_pöint-📌");
    assert_eq!(commands[0].title, "Maké pöint ä 📌");
    assert_eq!(commands[0].undo_label, "Prüfpunkt é 📌");

    let declaration_of = |id: String| {
        serde_json::json!({
            "capabilities": [],
            "commands": [ { "id": id, "title": "T", "kind": "Command",
                            "undo_label": "U" } ]
        })
    };
    let (commands, problems) = parse_declared_commands(
        &declaration_of("ä".repeat(MAX_OP_ID_LEN)),
        &gate_only(),
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(commands[0].id, "ä".repeat(MAX_OP_ID_LEN));
    let (commands, problems) = parse_declared_commands(
        &declaration_of("ä".repeat(MAX_OP_ID_LEN + 1)),
        &gate_only(),
    );
    assert!(commands.is_empty());
    assert!(
        problems[0].contains("longer than 128 characters"),
        "{problems:?}"
    );
}

/// The bridge list reports a multi-byte id, title and undo label exactly.
#[test]
fn op_invoke_plugin_commands_bridge_lists_multi_byte_text_exactly() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.unicode.plugin",
        TEST_MULTIBYTE_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let listed = app.automation_op(r#"{"op":"plugin_commands"}"#);
    assert_eq!(listed["ok"], true);
    let commands = listed["commands"].as_array().expect("commands is a list");
    let entry = commands
        .iter()
        .find(|command| command["plugin"] == "test.unicode.plugin")
        .expect("the multi-byte plugin is listed");
    assert_eq!(entry["id"], "tëst.maké_pöint-📌");
    assert_eq!(entry["title"], "Maké pöint ä 📌");
    assert_eq!(entry["undo_label"], "Prüfpunkt é 📌");
}

/// The run resolves a multi-byte id exactly, opens the step with the
/// multi-byte undo label, and reports a multi-byte argument key in a
/// per-field refusal without mis-slicing it.
#[test]
fn op_invoke_plugin_command_carries_multi_byte_text_through_the_run() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.unicode.plugin",
        TEST_MULTIBYTE_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.unicode.plugin","#,
        r#""command":"tëst.maké_pöint-📌","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[7,8,9],"#,
        r#""/civil/description":"flägle"}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["command"], "tëst.maké_pöint-📌");
    assert_eq!(result["undo_step"]["label"], "Prüfpunkt é 📌");
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "exactly one undo step"
    );
    // A multi-byte argument key outside the schema is refused with its
    // path intact.
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.unicode.plugin","#,
        r#""command":"tëst.maké_pöint-📌","#,
        r#""args":{"kind":"cogo_point","präms":{"x":1}}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("/präms"), "{error}");
}

/// A declared command runs under the plugin the request names and under no
/// other: plugin B cannot run a command only plugin A declares (the
/// refusal names both), and when both plugins declare the same command id,
/// the run takes B's own declaration — B's undo label opens the step.
#[test]
fn op_invoke_plugin_command_runs_under_the_named_plugins_identity_only() {
    let _a = crate::plugin::writes::install_test_declarations(
        "test.a.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1"],"#,
            r#""commands":["#,
            r#"{ "id": "test.shared.command", "title": "A's make", "kind": "HostOp","#,
            r#""op": "entity.create@1","#,
            r#""input_schema": { "type": "object" }, "#,
            r#""undo_label": "A step" },"#,
            r#"{ "id": "test.a.only", "title": "A only", "kind": "Command","#,
            r#""undo_label": "A only" } ]}"#,
        ),
    );
    let _b = crate::plugin::writes::install_test_declarations(
        "test.b.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1"],"#,
            r#""commands":["#,
            r#"{ "id": "test.shared.command", "title": "B's make", "kind": "HostOp","#,
            r#""op": "entity.create@1","#,
            r#""input_schema": { "type": "object" }, "#,
            r#""undo_label": "B step" } ]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.b.plugin","#,
        r#""command":"test.a.only","args":{}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("test.b.plugin"), "{error}");
    assert!(error.contains("test.a.only"), "{error}");
    assert!(error.contains("declares no command"), "{error}");
    // The same id under both plugins: the run takes B's declaration —
    // B's undo label opens the step, under B's identity.
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.b.plugin","#,
        r#""command":"test.shared.command","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[3,4,5]}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["plugin"], "test.b.plugin");
    assert_eq!(result["undo_step"]["label"], "B step");
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1);
}

/// The commands read over the response cap: a plugin whose full list would
/// not fit the 1 MiB op-response frame gets the bounded fallback answer —
/// no results, never an over-cap frame — and another plugin's read is
/// answered in full.
#[test]
fn op_invoke_commands_read_bounds_an_answer_that_would_exceed_the_response_cap() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpFrameError, OpItemOutcome, OpRequest};
    // 256 commands, each with a schema of a few hundred nodes: every
    // command is inside the declared limits, and the full list is far over
    // the 1 MiB frame.
    let mut text = String::from(r#"{"capabilities":[],"commands":["#);
    for index in 0..256 {
        if index > 0 {
            text.push(',');
        }
        let mut properties = String::new();
        for field in 0..300 {
            if field > 0 {
                properties.push(',');
            }
            properties.push_str(&format!(r#""f{field}":{{"type":"string"}}"#));
        }
        text.push_str(&format!(
            concat!(
                r#"{{"id":"test.big.command{index}","title":"Big {index}","#,
                r#""kind":"HostOp","op":"entity.create@1","#,
                r#""input_schema":{{"type":"object","properties":{{{properties}}}}},"#,
                r#""undo_label":"Big {index}"}}"#
            ),
            index = index,
            properties = properties,
        ));
    }
    text.push_str("]}");
    let big: &'static str = Box::leak(text.into_boxed_str());
    let _big =
        crate::plugin::writes::install_test_declarations("test.commands.big", big);
    let _small = crate::plugin::writes::install_test_declarations(
        "test.commands.small",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let read = |host: &mut HostSession<'_>, plugin_id: &str| {
        let request =
            OpRequest::new(41, ocs_plugin_api::ops::OP_COMMANDS, 1, "{}".to_owned());
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            plugin_id,
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    // The premise: the big plugin's full answer does not fit the frame.
    let (big_commands, problems) = ocs_plugin_api::ops::parse_declared_commands(
        &serde_json::from_str::<serde_json::Value>(big).unwrap(),
        &gate_only(),
    );
    assert!(problems.is_empty(), "{problems:?}");
    let full = ocs_plugin_api::ops::commands_response(
        "test.commands.big",
        &big_commands,
        &OpRequest::new(41, ocs_plugin_api::ops::OP_COMMANDS, 1, "{}".to_owned()),
    )
    .unwrap();
    // The premise: the full answer does not fit the frame. The applied
    // item's summary cap (64 KiB) refuses it before the 1 MiB frame cap is
    // measured; either refusal takes the same bounded fallback below.
    assert!(
        matches!(
            ocs_plugin_api::ops::encode_op_response(&full),
            Err(
                OpFrameError::JsonTooLarge { .. } | OpFrameError::ResponseTooLarge(_)
            )
        ),
        "the premise: the full answer is over the frame caps"
    );
    // The plugin gets the bounded fallback: an answer with no results.
    let PluginResponse::OpResult(response) = read(&mut host, "test.commands.big") else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(
        response.results.is_empty(),
        "the bounded fallback answer, not an over-cap frame: {} results",
        response.results.len()
    );
    // No other plugin is affected: the small read is answered in full.
    let PluginResponse::OpResult(response) = read(&mut host, "test.commands.small") else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 1);
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the read applies its item");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["plugin"], "test.commands.small");
    assert_eq!(summary["commands"].as_array().map(Vec::len), Some(2));
}
