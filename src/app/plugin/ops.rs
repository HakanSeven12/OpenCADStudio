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
//! answered in `plugin::reads`) — and the write `entity.create@1` (S05a,
//! `plugin::writes`), which checks the calling plugin's write capability
//! against the authenticated id the request arrives with and opens the
//! request's undo step — and the change and delete ops `entity.update@1`
//! and `entity.delete@1` (S05b, `plugin::updates`), which serve the kinds
//! the host's own change and removal functions cover, behind the same
//! capability, and since S05c join the calling plugin's open undo group
//! (`undo.mode` `JoinExisting`, or `Auto` while the group is open) — of the
//! write ops only `entity.update@1` takes best-effort requests. Operations
//! are added here per stage; each brings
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
            let (document, revision) = (context.session.document(), context.session.revision());
            crate::plugin::reads::entity_get(document, revision, request)
        }
        ops::OP_PAGE => {
            let (document, revision) = (context.session.document(), context.session.revision());
            crate::plugin::reads::entity_page(document, revision, request)
        }
        ops::OP_RESOLVE => {
            let (document, revision) = (context.session.document(), context.session.revision());
            crate::plugin::reads::entity_resolve(document, revision, request)
        }
        ops::OP_AGGREGATE => {
            let (document, revision) = (context.session.document(), context.session.revision());
            crate::plugin::reads::entity_aggregate(document, revision, request)
        }
        ops::OP_DEPENDENTS => {
            let (document, revision) = (context.session.document(), context.session.revision());
            crate::plugin::reads::entity_dependents(document, revision, request)
        }
        ops::OP_LIST => {
            let (document, revision) = (context.session.document(), context.session.revision());
            crate::plugin::reads::entity_list(document, revision, request)
        }
        ops::OP_CREATE => crate::plugin::writes::entity_create(context, request),
        ops::OP_UPDATE => crate::plugin::updates::entity_update(context, request),
        ops::OP_DELETE => crate::plugin::updates::entity_delete(context, request),
        _ => ops::invoke_builtin(request),
    }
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
    /// per item; over an empty drawing nothing else can be served.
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
            // Without a selector the item is refused, not applied.
            let response = invoke(&request(op_id)).unwrap();
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Rejected { code, .. } if code == "InvalidRequest"
            ));
            assert_eq!(response.undo_step, None);
        }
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
}
