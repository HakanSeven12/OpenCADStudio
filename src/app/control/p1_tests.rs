//! Integration tests for the P1/P2 automation operations — template flows,
//! close, sysvar, layouts/page setups, cross-document copy, groups,
//! selection sets, per-page plotting, where filters and hatch readout.

#![cfg(test)]

use crate::app::OpenCADStudio;
use serde_json::{json, Value};
use crate::ui::window::wblock::WblockMsg;
use crate::ui::properties::PropMsg;
use crate::command::result::DocumentEdit;
use crate::ui::messages::HistoryMsg;

mod constraints;
mod copying;
mod documents;
mod files;
mod operations;
mod requests;
mod sheet_objects;
mod sheet_scales;

/// An id that no open document of `app` has. Document ids come from one
/// counter for the whole test process, so a fixed number can be the id of
/// a document the test itself opened when other tests ran first.
fn missing_document_id(app: &OpenCADStudio) -> u64 {
    app.tabs.iter().map(|tab| tab.id).max().unwrap_or(0) + 1
}

/// Envelope mutation against the active document: fills `{doc}` with the
/// document_id read from state, like every external client must.
fn mutate(app: &mut OpenCADStudio, request: &str) -> Value {
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    app.automation_op(&request.replacen("{doc}", &doc.to_string(), 1))
}

fn count_type(app: &mut OpenCADStudio, kind: &str) -> u64 {
    let q = app.automation_op(&format!(
        r#"{{"op":"query","type":"{kind}","detail":"summary"}}"#
    ));
    q["count"].as_u64().unwrap()
}

/// The protocol envelope a bridge supplies, for the operations the
/// automation surface does not carry (a grip drag lives in the control
/// surface only).
fn control(app: &mut OpenCADStudio, mut op: Value) -> Value {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
    let state = app.control_state();
    op["protocol"] = json!(1);
    op["document_id"] = state["document_id"].clone();
    op["revision"] = state["revision"].clone();
    op["client_id"] = json!("test");
    op["request_id"] = json!(format!("p1-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed)));
    let (response, task) = app.control_request(op);
    let _ = app.drive_headless_task(task);
    response
}

#[path = "polyline_preservation_tests.rs"]
mod polyline_preservation_tests;
