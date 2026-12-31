//! Transactions a client holds open, and checkpoints it can go back to.

use super::*;

/// How long an automation transaction may stay open before the next request
/// rolls it back automatically.
const TRANSACTION_TTL_SECS: u64 = 600;

/// Operations the transaction owner may not run while its transaction holds
/// the history scope; they would replace, split or escape the single entry.
fn transaction_disallowed_op(op: &str) -> bool {
    matches!(
        op,
        "undo"
            | "redo"
            | "new"
            | "open"
            | "activate"
            | "switch_document"
            | "close"
            | "save"
            | "save_verified"
            | "tx_begin"
            | "checkpoint_save"
            | "checkpoint_restore"
            | "checkpoint_discard"
    )
}

impl OpenCADStudio {
    pub(super) fn expire_open_transaction(&mut self) {
        let Some((i, tx)) = self.open_transaction_tab() else {
            return;
        };
        if tx.started.elapsed() < std::time::Duration::from_secs(TRANSACTION_TTL_SECS) {
            return;
        }
        self.rollback_transaction(i);
        self.command_line
            .push_info(crate::t!("Transaction rolled back after its time limit elapsed.").as_ref());
    }

    pub(super) fn transaction_request_refusal(
        &self,
        op: &str,
        query: bool,
        client: &str,
        req: &Value,
    ) -> Option<Value> {
        if query || op == "capture" {
            return None;
        }
        let (tx_tab, tx) = self.open_transaction_tab()?;
        if matches!(op, "tx_commit" | "tx_rollback") {
            if client != tx.client {
                return Some(failure(
                    "transaction_busy",
                    format!("Transaction '{}' belongs to another client", tx.id),
                ));
            }
            if tx_tab != self.active_tab
                || req["document_id"]
                    .as_u64()
                    .is_some_and(|id| id != tx.document_id)
            {
                return Some(failure(
                    "transaction_busy",
                    "Commit or roll back the open transaction on its own document first",
                ));
            }
            if let Some(tx_id) = req["tx_id"].as_str() {
                if tx_id != tx.id {
                    return Some(failure(
                        "transaction_mismatch",
                        format!("Open transaction is '{}', not '{tx_id}'", tx.id),
                    ));
                }
            }
            return None;
        }
        if client != tx.client {
            return Some(failure(
                "transaction_busy",
                format!(
                    "Another client holds an open transaction on document {}",
                    tx.document_id
                ),
            ));
        }
        if transaction_disallowed_op(op) {
            return Some(failure(
                "operation_not_allowed_in_transaction",
                format!(
                    "Operation '{op}' is not allowed while a transaction is open; commit or roll it back first"
                ),
            ));
        }
        if tx_tab != self.active_tab || self.tabs[self.active_tab].id != tx.document_id {
            return Some(failure(
                "transaction_busy",
                "Finish the open transaction on its document before changing another document",
            ));
        }
        None
    }

    pub(super) fn control_tx_begin(&mut self, req: &Value) -> Result<(), Value> {
        let i = self.active_tab;
        if self.open_transaction_tab().is_some() {
            return Err(failure(
                "transaction_busy",
                "Another transaction is already open",
            ));
        }
        if self.tabs[i].is_start {
            return Err(failure("no_document", "Create or open a drawing first"));
        }
        let tx_id = string(req, "request_id")?.to_owned();
        let label = req["label"]
            .as_str()
            .filter(|label| !label.trim().is_empty())
            .unwrap_or("Transaction")
            .to_owned();
        if label.len() > 128 {
            return Err(failure(
                "invalid_label",
                "label must be at most 128 bytes",
            ));
        }
        let client = req["client_id"].as_str().unwrap_or("default").to_owned();
        self.begin_transaction(i, tx_id.clone(), label.clone(), client)
            .map_err(|error| failure("scope_busy", error))?;
        let document_id = self.tabs[i].id;
        let undo_depth = self.tabs[i].history.transaction.as_ref().map(|tx| tx.undo_depth);
        self.set_control_result(json!({
            "tx_id": tx_id,
            "label": label,
            "document_id": document_id,
            "undo_depth": undo_depth,
        }));
        Ok(())
    }

    pub(super) fn control_tx_commit(&mut self, req: &Value) -> Result<(), Value> {
        let i = self.active_tab;
        let Some(tx) = self.tabs[i].history.transaction.clone() else {
            return Err(failure("no_transaction", "No open transaction"));
        };
        let client = req["client_id"].as_str().unwrap_or("default");
        if tx.client != client {
            return Err(failure(
                "transaction_busy",
                format!("Transaction '{}' belongs to another client", tx.id),
            ));
        }
        if let Some(tx_id) = req["tx_id"].as_str() {
            if tx_id != tx.id {
                return Err(failure(
                    "transaction_mismatch",
                    format!("Open transaction is '{}', not '{tx_id}'", tx.id),
                ));
            }
        }
        let (label, entries) = self
            .commit_transaction(i)
            .ok_or_else(|| failure("no_transaction", "No open transaction"))?;
        let document_id = self.tabs[i].id;
        let undo_depth = self.tabs[i].history.undo_stack.len();
        self.set_control_result(json!({
            "tx_id": tx.id,
            "label": label,
            "document_id": document_id,
            "entries": entries,
            "committed": entries > 0,
            "undo_depth": undo_depth,
        }));
        Ok(())
    }

    pub(super) fn control_tx_rollback(&mut self, req: &Value) -> Result<(), Value> {
        let i = self.active_tab;
        let Some(tx) = self.tabs[i].history.transaction.clone() else {
            return Err(failure("no_transaction", "No open transaction"));
        };
        let client = req["client_id"].as_str().unwrap_or("default");
        if tx.client != client {
            return Err(failure(
                "transaction_busy",
                format!("Transaction '{}' belongs to another client", tx.id),
            ));
        }
        if let Some(tx_id) = req["tx_id"].as_str() {
            if tx_id != tx.id {
                return Err(failure(
                    "transaction_mismatch",
                    format!("Open transaction is '{}', not '{tx_id}'", tx.id),
                ));
            }
        }
        let undone_entries = self
            .rollback_transaction(i)
            .ok_or_else(|| failure("no_transaction", "No open transaction"))?;
        let document_id = self.tabs[i].id;
        let undo_depth = self.tabs[i].history.undo_stack.len();
        self.set_control_result(json!({
            "tx_id": tx.id,
            "label": tx.label,
            "document_id": document_id,
            "undone_entries": undone_entries,
            "rolled_back": undone_entries > 0,
            "undo_depth": undo_depth,
        }));
        Ok(())
    }

    fn checkpoint_name(req: &Value) -> Result<String, Value> {
        let name = req["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| failure("invalid_name", "Supply a non-empty checkpoint name"))?;
        if name.len() > 128 {
            return Err(failure("invalid_name", "name must be at most 128 bytes"));
        }
        Ok(name.to_owned())
    }

    pub(super) fn control_checkpoint_list(&self) -> Value {
        let tab = &self.tabs[self.active_tab];
        json!({
            "ok": true,
            "document_id": tab.id,
            "undo_depth": tab.history.undo_stack.len(),
            "redo_depth": tab.history.redo_stack.len(),
            "transaction": tab.history.transaction.as_ref().map(|tx| json!({
                "tx_id": tx.id,
                "label": tx.label,
                "client_id": tx.client,
                "undo_depth": tx.undo_depth,
            })),
            "checkpoints": tab.history.checkpoints.iter().map(|checkpoint| json!({
                "name": checkpoint.name,
                "undo_depth": checkpoint.undo_depth,
                "revision": checkpoint.revision,
            })).collect::<Vec<_>>(),
        })
    }

    pub(super) fn control_checkpoint_save(&mut self, req: &Value) -> Result<(), Value> {
        let name = Self::checkpoint_name(req)?;
        let i = self.active_tab;
        let evicted = self.save_history_checkpoint(i, name.clone());
        let checkpoint = self.tabs[i]
            .history
            .checkpoints
            .iter()
            .find(|checkpoint| checkpoint.name == name)
            .map(|checkpoint| (checkpoint.undo_depth, checkpoint.revision));
        let (undo_depth, revision) = checkpoint.ok_or_else(|| {
            failure(
                "checkpoint_failed",
                "The checkpoint could not be recorded at the current state",
            )
        })?;
        let mut result = json!({
            "name": name,
            "document_id": self.tabs[i].id,
            "undo_depth": undo_depth,
            "revision": revision,
        });
        if let Some(evicted) = evicted {
            result["evicted"] = json!(evicted);
        }
        self.set_control_result(result);
        Ok(())
    }

    pub(super) fn control_checkpoint_restore(&mut self, req: &Value) -> Result<(), Value> {
        let name = Self::checkpoint_name(req)?;
        let i = self.active_tab;
        let (direction, steps) = self
            .restore_history_checkpoint(i, &name)
            .map_err(|code| match code {
                "checkpoint_not_found" => failure(
                    "checkpoint_not_found",
                    format!("No checkpoint named '{name}'"),
                ),
                _ => failure(
                    "stale_checkpoint",
                    "The checkpoint is no longer reachable on the undo stream",
                ),
            })?;
        self.set_control_result(json!({
            "name": name,
            "document_id": self.tabs[i].id,
            "direction": direction,
            "steps": steps,
            "undo_depth": self.tabs[i].history.undo_stack.len(),
            "revision": self.tabs[i].edit_revision,
        }));
        Ok(())
    }

    pub(super) fn control_checkpoint_discard(&mut self, req: &Value) -> Result<(), Value> {
        let name = Self::checkpoint_name(req)?;
        let i = self.active_tab;
        if !self.discard_history_checkpoint(i, &name) {
            return Err(failure(
                "checkpoint_not_found",
                format!("No checkpoint named '{name}'"),
            ));
        }
        self.set_control_result(json!({
            "name": name,
            "document_id": self.tabs[i].id,
        }));
        Ok(())
    }
}
