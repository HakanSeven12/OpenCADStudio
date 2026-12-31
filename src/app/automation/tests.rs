use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::RecoveryMsg;
use crate::ui::messages::LayoutMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::app::{Message, OpenCADStudio};
use serde_json::{Value, json};

mod commands;
mod documents;
mod entities;
mod opening;
mod plugins;
mod points;
mod queries;
mod running;
mod saving;
mod selecting;
mod serving;
mod transactions;

impl OpenCADStudio {
    /// The first message that `task` gives, not yet given to `update`: a
    /// test can change what a worker's result meets before it arrives.
    pub(in crate::app) fn first_task_message(task: iced::Task<Message>) -> Message {
        use iced::futures::StreamExt;
        let mut stream = iced_runtime::task::into_stream(task).expect("a task");
        loop {
            match iced::futures::executor::block_on(stream.next()) {
                Some(iced_runtime::Action::Output(message)) => return message,
                Some(_) => {}
                None => panic!("the task ended without a message"),
            }
        }
    }
}

// ---------- entity operations (P0) ----------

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
