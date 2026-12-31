use crate::ui::messages::LayoutMsg;
use super::*;

mod constraints;
mod dialogs;
mod edits;
mod measure;
mod opening;
mod picking;
mod plotting;
mod requests;

pub(super) fn request(app: &mut OpenCADStudio, mut req: Value) -> Value {
    let state = app.control_state();
    req["protocol"] = json!(1);
    req["document_id"] = state["document_id"].clone();
    req["revision"] = state["revision"].clone();
    req["client_id"] = json!("test");
    if req.get("request_id").is_none() {
        req["request_id"] = json!(format!("req-{}", app.control.serial));
    }
    let (r, t) = app.control_request(req.clone());
    app.drive_headless_task(t).unwrap();
    if matches!(r["status"].as_str(), Some("accepted" | "running")) {
        app.control_request(json!({"op":"operation","request_id":req["request_id"]}))
            .0
    } else {
        r
    }
}
