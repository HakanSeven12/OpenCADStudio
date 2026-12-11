//! The host's registry of host operations (API v47).
//!
//! A plugin runs an operation of this registry through
//! [`ocs_plugin_api::host::HostApi::op_invoke_for_plugin`]: it names the op
//! and sends
//! JSON text arguments, and the host checks the request against the op's
//! caps and rules and runs the op. The plugin receives no document record
//! for an op, and a new op adds a registry entry, not a wire variant (the
//! frames are `ocs_plugin_api::ops`).
//!
//! Today the registry holds the operations that need no host state — the
//! catalog read `ops.catalog@1` — the reads the host serves from
//! resident data: the kind-catalog read `entity.describe@1` (from the kind
//! registry, `plugin::kinds`, S03a) and the bounded value reads
//! `entity.get@1`, `entity.page@1` and `entity.resolve@1` (from the
//! document under each op's caps, `plugin::reads`, S03b), joined by the
//! aggregate and dependents reads `entity.aggregate@1` and
//! `entity.dependents@1` (S03c, the dependents lookup in
//! `plugin::dependents`), the kind listing `entity.list@1` (S03d, also
//! answered in `plugin::reads`) — the read-grant control
//! `entity.read_grant@1` (S03d, `plugin::grants`), which answers from the
//! tab's per-plugin grant ledger and whose grants the object-data reads
//! consume — and the write `entity.create@1` (S05a,
//! `plugin::writes`), which checks the calling plugin's write capability
//! against the authenticated id the request arrives with and opens the
//! request's undo step — and the change and delete ops `entity.update@1`
//! and `entity.delete@1` (S05b, `plugin::updates`), which serve the kinds
//! the host's own change and removal functions cover, behind the same
//! capability, and since S05c join the calling plugin's open undo group
//! (`undo.mode` `JoinExisting`, or `Auto` while the group is open) — of the
//! write ops only `entity.update@1` takes best-effort requests. The read
//! `ops.commands@1` (S07) answers the calling
//! plugin's own declared commands, parsed and validated once when the
//! plugin loaded; the helpers behind it serve the bridge reads
//! `plugin_commands` and `plugin_command`. Operations are added here per
//! stage; each brings
//! its argument schema, its caps, its tests and its check of the calling
//! plugin's rights.

use ocs_plugin_api::ops::{self, OpDescriptor, OpRequest, OpResponse};

use crate::app::plugin_host::HostSession;

/// What one op request runs against, built once per request by the host's
/// `op_invoke_for_plugin`: the authenticated calling plugin and the tab
/// session the op runs on. The `plugin_id` is the manifest id the transport
/// authenticated for the calling process — fixed by the connection, never
/// carried on the wire — so a plugin cannot invoke an op in another
/// plugin's name.
pub(crate) struct OpContext<'a, 'h> {
    /// The authenticated manifest id of the calling plugin.
    pub plugin_id: &'a str,
    /// The tab session: the reads answer from its document and drawing
    /// revision; the write op runs through it (undo group, creation,
    /// refresh).
    pub session: &'a mut HostSession<'h>,
}

/// Every operation this host serves, in catalog order.
pub fn catalog() -> Vec<OpDescriptor> {
    ops::builtin_ops().to_vec()
}

/// The host's read-grant row, byte and window maxima, as the catalog read
/// advertises them under `read_grant` and the bridge read lists them.
pub fn read_grant_maxima() -> serde_json::Value {
    serde_json::json!({
        "max_rows": ops::READ_GRANT_MAX_ROWS,
        "max_bytes": ops::READ_GRANT_MAX_BYTES,
        "max_window_ms": ops::READ_GRANT_MAX_WINDOW_MS,
    })
}

/// The short fingerprint of the whole kind catalog (S03a): a plugin caches
/// a kind's `entity.describe@1` catalog against it; the bridge read
/// `plugin_ops` lists the same value.
pub fn catalog_fingerprint() -> String {
    crate::plugin::kinds::catalog_fingerprint()
}

/// The catalog as the bridge reports it: one entry per op.
pub fn catalog_entries() -> Vec<serde_json::Value> {
    catalog()
        .into_iter()
        .map(|op| {
            serde_json::json!({
                "op_id": op.op_id,
                "effect": format!("{:?}", op.effect),
                "best_effort": op.best_effort,
                "max_items": op.max_items,
                "max_item_json_bytes": op.max_item_json_bytes,
                "max_request_bytes": op.max_request_bytes,
                "max_response_bytes": op.max_response_bytes,
                "max_rows_examined": op.max_rows_examined,
            })
        })
        .collect()
}

/// Runs a request against the registry. `Err` refuses the request as a whole
/// (a frame rule, or an op this host does not serve); an `Ok` response holds
/// the verdict on every item. The context carries the authenticated calling
/// plugin and the session (the active tab's document and its drawing
/// revision — the revision counter every answer reports, every page cursor
/// binds to and every create summary names); the kind registry serves
/// `entity.describe@1`, which needs neither.
pub(crate) fn invoke(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    match request.op_id.as_str() {
        ops::OP_DESCRIBE => crate::plugin::kinds::describe(request),
        ops::OP_GET => {
            let (document, revision, grants, generation) = context.session.read_parts();
            let mut budget = crate::plugin::grants::ReadBudget::new(context.plugin_id, generation, grants);
            crate::plugin::reads::entity_get(document, revision, &mut budget, request)
        }
        ops::OP_PAGE => {
            let (document, revision, grants, generation) = context.session.read_parts();
            let mut budget = crate::plugin::grants::ReadBudget::new(context.plugin_id, generation, grants);
            crate::plugin::reads::entity_page(document, revision, &mut budget, request)
        }
        ops::OP_RESOLVE => {
            let (document, revision, _, _) = context.session.read_parts();
            crate::plugin::reads::entity_resolve(document, revision, request)
        }
        ops::OP_AGGREGATE => {
            let (document, revision, grants, generation) = context.session.read_parts();
            let mut budget = crate::plugin::grants::ReadBudget::new(context.plugin_id, generation, grants);
            crate::plugin::reads::entity_aggregate(document, revision, &mut budget, request)
        }
        ops::OP_DEPENDENTS => {
            let (document, revision, grants, generation) = context.session.read_parts();
            let mut budget = crate::plugin::grants::ReadBudget::new(context.plugin_id, generation, grants);
            crate::plugin::reads::entity_dependents(document, revision, &mut budget, request)
        }
        ops::OP_LIST => {
            let (document, revision, grants, generation) = context.session.read_parts();
            let mut budget = crate::plugin::grants::ReadBudget::new(context.plugin_id, generation, grants);
            crate::plugin::reads::entity_list(document, revision, &mut budget, request)
        }
        ops::OP_READ_GRANT => crate::plugin::grants::entity_read_grant(context, request),
        ops::OP_CREATE => crate::plugin::writes::entity_create(context, request),
        ops::OP_UPDATE => crate::plugin::updates::entity_update(context, request),
        ops::OP_DELETE => crate::plugin::updates::entity_delete(context, request),
        ops::OP_STAGE => crate::plugin::staging::entity_stage(context, request),
        ops::OP_STAGE_DISCARD => crate::plugin::staging::entity_stage_discard(context, request),
        ops::OP_COMMANDS => ops::commands_response(
            context.plugin_id,
            &declared_commands_of(context.plugin_id),
            request,
        ),
        "civil_alignment_write" => {
            let mut results = Vec::with_capacity(request.items.len());
            for item in &request.items {
                let args: serde_json::Value = match serde_json::from_str(&item.args_json) {
                    Ok(v) => v,
                    Err(e) => {
                        results.push(ocs_plugin_api::ops::OpItemResult {
                            item_id: item.item_id,
                            outcome: ocs_plugin_api::ops::OpItemOutcome::Rejected {
                                code: "InvalidRequest".to_string(),
                                message: format!("Invalid JSON: {e}"),
                                field_errors: Vec::new(),
                            },
                        });
                        continue;
                    }
                };
                match context.session.civil_alignment_write(&args) {
                    Ok(summary) => results.push(ocs_plugin_api::ops::OpItemResult {
                        item_id: item.item_id,
                        outcome: ocs_plugin_api::ops::OpItemOutcome::Applied {
                            summary_json: summary.to_string(),
                        },
                    }),
                    Err(err_val) => results.push(ocs_plugin_api::ops::OpItemResult {
                        item_id: item.item_id,
                        outcome: ocs_plugin_api::ops::OpItemOutcome::Rejected {
                            code: err_val["code"].as_str().unwrap_or("WriteFailed").to_string(),
                            message: err_val["error"].as_str().unwrap_or(&err_val.to_string()).to_string(),
                            field_errors: Vec::new(),
                        },
                    }),
                }
            }
            Ok(OpResponse {
                request_id: request.request_id,
                results,
                undo_step: Some(ocs_plugin_api::ops::OpUndoStep {
                    step_id: crate::plugin::writes::next_step_id(),
                    label: "Write Civil Alignment".to_string(),
                }),
            })
        }
        _ => ops::invoke_builtin(request),
    }
}

/// The parsed declared commands of one plugin (S07): the manager's process
/// carries them, parsed and validated once at spawn. A test's installed
/// declarations stand in for a process (parsed through the same validation
/// the spawn runs); production never reads the stand-in.
pub(crate) fn declared_commands_of(
    plugin_id: &str,
) -> Vec<ocs_plugin_api::ops::DeclaredCommand> {
    let from_process = crate::plugin::external::with_manager(|manager| {
        manager
            .process(plugin_id)
            .map(|process| process.commands().to_vec())
    });
    #[cfg(test)]
    let from_process = from_process.or_else(|| {
        crate::plugin::writes::test_declarations(plugin_id).and_then(|text| {
            serde_json::from_str::<serde_json::Value>(text).ok().map(|json| {
                ocs_plugin_api::ops::parse_declared_commands(
                    &json,
                    &ocs_plugin_api::ops::DeclaredCommandGate::host(
                        ocs_plugin_api::manifest::API_VERSION,
                        &|id| crate::plugin::kinds::find_kind(id).is_some(),
                        &crate::plugin::kinds::recipe_field_fact,
                    ),
                )
                .0
            })
        })
    });
    from_process.unwrap_or_default()
}

/// One plugin's one declared command by ids (S07), for the bridge run
/// `plugin_command`. An unknown plugin or command id answers none.
pub(crate) fn declared_command_of(
    plugin_id: &str,
    command_id: &str,
) -> Option<ocs_plugin_api::ops::DeclaredCommand> {
    let from_process =
        crate::plugin::external::with_manager(|manager| {
            manager.declared_command(plugin_id, command_id)
        });
    #[cfg(test)]
    let from_process = from_process.or_else(|| {
        declared_commands_of(plugin_id)
            .into_iter()
            .find(|command| command.id == command_id)
    });
    from_process
}

/// The declared commands of every loaded plugin (S07) as
/// `(plugin id, commands)` in load order — the bridge read
/// `plugin_commands` lists them. Disabled plugins contribute nothing. A
/// test's installed declarations stand in for processes; production never
/// reads the stand-ins.
pub(crate) fn declared_commands_all(
    is_disabled: &dyn Fn(&str) -> bool,
) -> Vec<(String, Vec<ocs_plugin_api::ops::DeclaredCommand>)> {
    let loaded = crate::plugin::external::with_manager(|manager| {
        manager.declared_commands(|id| is_disabled(id))
    });
    // A test's installed declarations stand in for processes; production
    // never reads the stand-ins.
    #[cfg(test)]
    let mut plugins = loaded;
    #[cfg(not(test))]
    let plugins = loaded;
    #[cfg(test)]
    for (plugin_id, text) in crate::plugin::writes::test_declarations_all() {
        if plugins.iter().any(|(loaded, _)| *loaded == plugin_id) || is_disabled(&plugin_id) {
            continue;
        }
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
            let (commands, _) = ocs_plugin_api::ops::parse_declared_commands(
                &json,
                &ocs_plugin_api::ops::DeclaredCommandGate::host(
                    ocs_plugin_api::manifest::API_VERSION,
                    &|id| crate::plugin::kinds::find_kind(id).is_some(),
                    &crate::plugin::kinds::recipe_field_fact,
                ),
            );
            if !commands.is_empty() {
                plugins.push((plugin_id, commands));
            }
        }
    }
    plugins
}

/// Validates the arguments a bridge caller sent for a declared `HostOp`
/// command against the command's schema (S07): the same bounded-schema law
/// the record-write gate applies, with per-field reasons bounded like its.
pub(crate) fn validate_command_arguments(
    command_id: &str,
    schema: &serde_json::Value,
    args: &serde_json::Value,
) -> Result<(), String> {
    crate::plugin::record_schemas::schema_within_limits(schema).map_err(|reason| {
        format!("command {command_id:?} has an invalid schema: {reason}")
    })?;
    let validator = ocs_base::schema_validation::compile_validator(schema)
        .map_err(|reason| format!("command {command_id:?} has an invalid schema: {reason}"))?;
    let mut field_errors: Vec<String> = Vec::new();
    let mut truncated = false;
    for error in validator.iter_errors(args) {
        if field_errors.len() == ops::MAX_OP_FIELD_ERRORS {
            truncated = true;
            break;
        }
        // The path inside the arguments, with the root written as `/`. A
        // required or unexpected property is reported at the object, so the
        // field name is appended — the same shape the record-write gate's
        // reasons take (`ocs_base::schema_validation`).
        let mut path = error.instance_path().to_string();
        if path.is_empty() {
            path.push('/');
        }
        match error.kind() {
            // The missing (or unexpected) member: jsonschema reports the
            // error at the object, and carries the member as a JSON value.
            jsonschema::error::ValidationErrorKind::Required { property } => {
                if let Some(name) = property.as_str() {
                    path.push_str(&format!("/{}", name.replace('~', "~0").replace('/', "~1")));
                }
            }
            jsonschema::error::ValidationErrorKind::AdditionalProperties { unexpected } => {
                if let Some(name) = unexpected.first() {
                    path.push_str(&format!("/{}", name.replace('~', "~0").replace('/', "~1")));
                }
            }
            _ => {}
        }
        field_errors.push(format!("{path}: {error}"));
    }
    if field_errors.is_empty() {
        return Ok(());
    }
    let more = if truncated {
        " (further errors not shown)"
    } else {
        ""
    };
    Err(format!(
        "the arguments for command {command_id:?} do not match its schema: {}{more}",
        field_errors.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OP_CATALOG};

    fn request(op_id: &str) -> OpRequest {
        OpRequest {
            request_id: 11,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: "{}".to_owned(),
            }],
        }
    }

    /// Runs the dispatch the way the host's `op_invoke_for_plugin` does,
    /// over a fresh test document, with the calling plugin authenticated as
    /// `test.reads.plugin`.
    fn invoke(request: &OpRequest) -> Result<OpResponse, String> {
        let mut app = OpenCADStudio::new_for_test();
        let mut host = HostSession::new(&mut app, 0);
        let mut context = OpContext {
            plugin_id: "test.reads.plugin",
            session: &mut host,
        };
        super::invoke(&mut context, request)
    }

    #[test]
    fn catalog_read_answers_every_item_with_the_catalog() {
        let response = invoke(&request(OP_CATALOG)).unwrap();
        assert_eq!(response.request_id, 11);
        assert_eq!(response.undo_step, None);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the catalog read applies its item");
        };
        for op in catalog() {
            assert!(summary_json.contains(&op.op_id), "{} is listed", op.op_id);
        }
    }

    #[test]
    fn an_unknown_op_is_refused_before_any_item_runs() {
        let refusal = invoke(&request("civil.update@1")).unwrap_err();
        assert!(refusal.contains("does not serve"));
    }

    /// The kind-catalog read rides the same registry: a listed op with its
    /// own caps, answered from the kind registry.
    #[test]
    fn describe_is_served_from_the_kind_registry() {
        let mut describe = request(ocs_plugin_api::ops::OP_DESCRIBE);
        describe.items[0].args_json = r#"{"kind":"tin_surface"}"#.to_owned();
        let response = invoke(&describe).unwrap();
        let ocs_plugin_api::ops::OpItemOutcome::Applied { summary_json } =
            &response.results[0].outcome
        else {
            panic!("a known kind is applied");
        };
        assert!(summary_json.contains("AECC_TIN_SURFACE"));
        assert!(summary_json.contains("\"catalog_fingerprint\""));
        assert_eq!(catalog_fingerprint(), crate::plugin::kinds::catalog_fingerprint());
        let mut unknown_kind = request(ocs_plugin_api::ops::OP_DESCRIBE);
        unknown_kind.items[0].args_json = r#"{"kind":"nope"}"#.to_owned();
        let response = invoke(&unknown_kind).unwrap();
        assert!(matches!(
            &response.results[0].outcome,
            ocs_plugin_api::ops::OpItemOutcome::Rejected { code, .. } if code == "UnknownKind"
        ));
    }

    /// The create op routes to the writes module and follows its undo
    /// rules; over an empty document with an unknown caller every item is
    /// refused and nothing is created.
    #[test]
    fn the_create_op_routes_to_the_writes_module() {
        let mut create = request(ocs_plugin_api::ops::OP_CREATE);
        create.items[0].args_json =
            r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#.to_owned();
        create.undo = Some(ocs_plugin_api::ops::OpUndo {
            label: "test".to_owned(),
            mode: ocs_plugin_api::ops::OpUndoMode::Auto,
        });
        let response = invoke(&create).unwrap();
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "WriteNotAllowed"
        ));
        assert_eq!(response.undo_step, None);
    }

    /// The bounded reads route to the reads module and refuse a selector
    /// per item; over an empty drawing nothing else can be served. A read
    /// without the caller's grant is refused with `NoReadGrant` before its
    /// selector is judged.
    #[test]
    fn the_bounded_reads_route_with_their_registry_rules() {
        for op_id in [
            ocs_plugin_api::ops::OP_GET,
            ocs_plugin_api::ops::OP_PAGE,
            ocs_plugin_api::ops::OP_RESOLVE,
        ] {
            // The registry rules run first: undo settings are refused per
            // item before the op itself runs.
            let mut read = request(op_id);
            read.items[0].args_json = "{}".to_owned();
            read.undo = Some(ocs_plugin_api::ops::OpUndo {
                label: "read".to_owned(),
                mode: ocs_plugin_api::ops::OpUndoMode::Auto,
            });
            let response = invoke(&read).unwrap();
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"
            ));
            // Without a selector the item is refused, not applied — for the
            // two object-data reads with the grant missing, the grant
            // refusal comes first.
            let response = invoke(&request(op_id)).unwrap();
            let expected = if op_id == ocs_plugin_api::ops::OP_RESOLVE {
                "InvalidRequest"
            } else {
                "NoReadGrant"
            };
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Rejected { code, .. } if code == expected
            ));
            assert_eq!(response.undo_step, None);
        }
    }

    /// The read-grant op routes to the grants module: an ill-formed
    /// acquire is refused per item, and a well-formed one is answered with
    /// a grant the caller's following reads name. Another caller's grant
    /// is unknown to this one. One app carries the ledger across the
    /// calls, the way a host does.
    #[test]
    fn the_read_grant_op_routes_to_the_grants_module() {
        use crate::app::plugin_host::HostSession;
        let mut app = OpenCADStudio::new_for_test();
        let mut host = HostSession::new(&mut app, 0);
        let mut context = OpContext {
            plugin_id: "test.reads.plugin",
            session: &mut host,
        };
        let run = |context: &mut OpContext<'_, '_>, op_id: &str, args: &str| {
            let mut request = request(op_id);
            request.items[0].args_json = args.to_owned();
            super::invoke(context, &request).unwrap()
        };
        let response = run(&mut context, ops::OP_READ_GRANT, "{}");
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "InvalidRequest"
        ));
        let response = run(
            &mut context,
            ops::OP_READ_GRANT,
            r#"{"requested_rows":1000,"requested_bytes":100000,"window_ms":3600000}"#,
        );
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("a well-formed acquire is applied");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        let grant_id = summary["grant_id"].as_str().expect("a grant id").to_owned();
        assert_eq!(summary["row_cap"], 1000);
        assert_eq!(summary["byte_cap"], 100000);
        // A get naming the grant passes the grant check (and fails on its
        // unknown handle instead); another caller's grant is unknown.
        let with_grant = format!(
            r#"{{"handle":"2A","paths":["/common/handle"],"grant_id":"{grant_id}"}}"#
        );
        let response = run(&mut context, ops::OP_GET, &with_grant);
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "UnknownHandle"
        ));
        let other = run(
            &mut context,
            ops::OP_GET,
            r#"{"handle":"2A","paths":["/common/handle"],"grant_id":"OCSGR1-999"}"#,
        );
        assert!(matches!(
            &other.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "UnknownGrant"
        ));
        assert_eq!(response.undo_step, None);
    }

    #[test]
    fn undo_settings_on_a_read_are_rejected_per_item() {
        let mut request = request(OP_CATALOG);
        request.undo = Some(ocs_plugin_api::ops::OpUndo {
            label: "catalog".to_owned(),
            mode: ocs_plugin_api::ops::OpUndoMode::Auto,
        });
        let response = invoke(&request).unwrap();
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"
        ));
        assert_eq!(response.undo_step, None);
    }

    // ── S07: declared commands ────────────────────────────────────────────

    /// The commands a test installs stand in for a parsed process (the
    /// declarations are parsed through the same validation the spawn runs).
    const COMMAND_DECLARATIONS: &str = concat!(
        r#"{"capabilities":["entity.write.cogo_point@1"],"#,
        r#""commands":["#,
        r#"{ "id": "test.make_point", "title": "Make point", "kind": "HostOp","#,
        r#""op": "entity.create@1","#,
        r#""input_schema": { "type": "object", "properties": { "kind": "#,
        r#"{ "type": "string" } }, "required": ["kind"] }, "#,
        r#""undo_label": "Plugin point" },"#,
        r#"{ "id": "test.adjust", "title": "Adjust", "kind": "Command","#,
        r#""undo_label": "Adjust" } ]}"#,
    );

    /// The read `ops.commands@1` answers the calling plugin's own declared
    /// commands — and a plugin whose declarations carry none with an empty
    /// list.
    #[test]
    fn the_commands_read_answers_the_caller_with_and_without_commands() {
        let invoke_as = |plugin_id: &str| {
            let mut app = OpenCADStudio::new_for_test();
            let mut host = HostSession::new(&mut app, 0);
            let mut context = OpContext {
                plugin_id,
                session: &mut host,
            };
            super::invoke(&mut context, &request(ocs_plugin_api::ops::OP_COMMANDS))
        };
        let _declared = crate::plugin::writes::install_test_declarations(
            "test.commands.plugin",
            COMMAND_DECLARATIONS,
        );
        let response = invoke_as("test.commands.plugin").unwrap();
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
        assert_eq!(summary["commands"][0]["op"], "entity.create@1");
        assert_eq!(summary["commands"][1]["kind"], "Command");

        let _plain = crate::plugin::writes::install_test_declarations(
            "test.commands.plain",
            r#"{"capabilities":[]}"#,
        );
        let response = invoke_as("test.commands.plain").unwrap();
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("a plugin without commands is answered too");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        assert_eq!(summary["commands"].as_array().map(Vec::len), Some(0));
    }

    /// The command-argument gate: a valid call passes, a broken one is
    /// refused with per-field paths, and the reason names the command.
    #[test]
    fn command_arguments_are_validated_per_field() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": { "kind": { "type": "string" }, "size":
                { "type": "integer", "minimum": 1 } },
            "required": ["kind"],
            "additionalProperties": false
        });
        let valid = serde_json::json!({ "kind": "cogo_point" });
        assert!(validate_command_arguments("test.make_point", &schema, &valid).is_ok());
        let refusal = validate_command_arguments(
            "test.make_point",
            &schema,
            &serde_json::json!({ "kind": 7, "size": 0, "extra": true }),
        )
        .unwrap_err();
        assert!(refusal.contains("test.make_point"), "{refusal}");
        assert!(refusal.contains("/kind"), "{refusal}");
        assert!(refusal.contains("/size"), "{refusal}");
        assert!(refusal.contains("/extra"), "{refusal}");
    }
}
