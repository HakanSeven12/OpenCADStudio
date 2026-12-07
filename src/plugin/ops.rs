//! The host's registry of host operations (API v47).
//!
//! A plugin runs an operation of this registry through
//! [`ocs_plugin_api::host::HostApi::op_invoke`]: it names the op and sends
//! JSON text arguments, and the host checks the request against the op's
//! caps and rules and runs the op. The plugin receives no document record
//! for an op, and a new op adds a registry entry, not a wire variant (the
//! frames are `ocs_plugin_api::ops`).
//!
//! Today the registry holds the operations that need no host state — the
//! catalog read `ops.catalog@1` — and the kind-catalog read
//! `entity.describe@1`, which the host serves from its kind registry
//! (`plugin::kinds`, S03a). Reads need no plugin identity yet and read no
//! document rows. Operations on resident data are added here per stage
//! (S03 onward); each brings its argument
//! schema, its caps, its tests and its check of the calling plugin's
//! rights.

use ocs_plugin_api::ops::{self, OpDescriptor, OpRequest, OpResponse};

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
/// the verdict on every item. `entity.describe@1` is served by the kind
/// registry, which applies the same registry rules first.
pub fn invoke(request: &OpRequest) -> Result<OpResponse, String> {
    if request.op_id == ops::OP_DESCRIBE {
        return crate::plugin::kinds::describe(request);
    }
    ops::invoke_builtin(request)
}

#[cfg(test)]
mod tests {
    use super::*;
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
