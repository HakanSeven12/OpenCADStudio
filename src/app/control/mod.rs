//! Semantic control shared by the GUI, headless client and web adapter.
use super::{Message, OpenCADStudio};
use crate::command::{InputKind, StepInput};
use iced::Task;
use serde_json::{json, Value};
use std::{collections::VecDeque, sync::OnceLock};
pub use crate::ui::messages::{Envelope, Reply};
mod capture;
mod commands;
mod measure;
mod transactions;
pub(super) use commands::active_command_metadata;
use commands::{command_category, command_examples, command_selection_policy};

#[cfg(not(target_arch = "wasm32"))]
mod transport;
#[cfg(not(target_arch = "wasm32"))]
pub(super) use transport::{active_connections, serve_headless, subscribe};
#[cfg(target_arch = "wasm32")]
pub(super) fn active_connections() -> usize {
    0
}

fn ifc_preview_info(dialog: &crate::ui::window::ifc_plan::IfcPlanDialog) -> Value {
    let p = &dialog.preview;
    json!({
        "status":p.status(), "cut_and_depth":dialog.elevations(),
        "lines":p.picture.as_ref().map(|f| f.count),
        "elapsed_ms":p.picture.as_ref().map(|f| f.elapsed_ms),
        "error":p.failure
    })
}

pub(super) fn session_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let mut bytes = [0u8; 16];
        if getrandom::fill(&mut bytes).is_ok() {
            return bytes.iter().map(|v| format!("{v:02x}")).collect();
        }
        #[cfg(target_arch = "wasm32")]
        {
            format!("web-{}", js_sys::Date::now())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("fallback-{}-{nanos}", std::process::id())
        }
    })
}

/// Answering a control request: a native caller's channel, or the web
/// page's result queue (`web_store`).
pub(crate) trait ReplySend {
    fn send(self, value: Value);
}

impl ReplySend for Reply {
    fn send(self, value: Value) {
        match self {
            Self::Native(sender) => {
                let _ = sender.send(value);
            }
            Self::Web(id) => web_store(id, value),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn web_store(_: String, _: Value) {}

#[cfg(target_arch = "wasm32")]
static WEB_QUEUE: std::sync::Mutex<VecDeque<(String, Value)>> =
    std::sync::Mutex::new(VecDeque::new());
#[cfg(target_arch = "wasm32")]
static WEB_RESULTS: std::sync::Mutex<VecDeque<(String, Value)>> =
    std::sync::Mutex::new(VecDeque::new());
#[cfg(target_arch = "wasm32")]
static WEB_TICKET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[cfg(target_arch = "wasm32")]
fn web_store(id: String, value: Value) {
    let mut queue = WEB_RESULTS.lock().unwrap_or_else(|e| e.into_inner());
    queue.push_back((id, value));
    while queue.len() > 64 {
        queue.pop_front();
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn ocs_control_submit(request: String) -> String {
    let serial = WEB_TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = format!("web-{}-{serial}", js_sys::Date::now());
    let value = serde_json::from_str(&request)
        .unwrap_or_else(|error| json!({"op":"invalid","parse_error":error.to_string()}));
    let mut queue = WEB_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if queue.len() >= 64 {
        drop(queue);
        web_store(id.clone(), failure("busy", "Web control queue full"));
    } else {
        queue.push_back((id.clone(), value));
    }
    id
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn ocs_control_take(id: &str) -> Option<String> {
    let mut queue = WEB_RESULTS.lock().unwrap_or_else(|e| e.into_inner());
    let position = queue.iter().position(|(candidate, _)| candidate == id)?;
    queue.remove(position).map(|(_, value)| value.to_string())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn web_request() -> Option<Envelope> {
    let mut queue = WEB_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let (id, request) = queue.pop_front()?;
    Some(Envelope {
        request,
        reply: Reply::Web(id),
    })
}
#[derive(Default)]
pub(super) struct State {
    pending: Option<Operation>,
    completed: VecDeque<(String, Value, Value)>,
    owner: Option<(u64, String)>,
    pub enabled: bool,
    /// The MCP button's last state, restored at the next start (#3126). Only
    /// the button writes it: a client's `stop` must not outlive the session.
    pub start_enabled: bool,
    /// Set by the first control request of the session (or by a web host's
    /// boot-time opt-in): while control is enabled, startup prompts that
    /// would block automation — the donation prompt — are suppressed (#1349).
    pub automation_seen: bool,
    serial: u64,
    events: VecDeque<Value>,
    /// Monotonic counter bumped on every real selection change, so clients
    /// can detect highlight changes without polling the full selection.
    selection_revision: u64,
    pub(super) routing: bool,
    /// An idle rollover belongs to the view, not to the operation that
    /// changed a layer. The operation must not wait for background picking.
    pub(super) idle_rollover: Option<Task<Message>>,
    /// Live `user_select` request — the client asked the person at the screen
    /// to pick entities; Some until that person answers with Enter/Escape.
    pub(super) user_select: Option<UserSelectSession>,
    /// Live `getpoint` request — the client asked for one picked point; Some
    /// until the person clicks (answer) or presses Escape (cancel).
    pub(super) get_point: Option<UserPointSession>,
    /// `capture` request parked until the window has drawn another frame:
    /// screenshotting in the same batch as the state change used to return the
    /// previous frame (C11). Cleared by `on_control_capture_frame`.
    pub(super) capture_frame_pending: bool,
    /// Shared cancellation token for an in-flight off-screen `capture` worker.
    pub(super) capture_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Whether the parked capture actually waited for a redraw (vs. the
    /// anti-hang timer). Reported in the capture result as `waited_for_frame`.
    pub(super) capture_after_redraw: bool,
    /// Web: when a parked capture gives up. Only a presented frame can be
    /// read back on wasm, and a hidden or idle tab may never present one, so
    /// the timer tick fails the capture past this instant instead of letting
    /// it hold the control slot forever.
    #[cfg(target_arch = "wasm32")]
    pub(super) capture_deadline: Option<iced::time::Instant>,
    /// The final entity changes of a history step that restored a
    /// document-level snapshot. Such a step bumps geometry as a whole, so the
    /// journal cannot name what moved; the step's own delta can, and the
    /// response of the request that ran it reports these instead of `null`.
    history_changes: Option<Vec<(document::Handle, crate::scene::ChangeKind)>>,
}

/// The pending half of an interactive `user_select` operation (`interactive`
/// module owns the flow): which request it answers, which document's
/// selection to read, and the filter the answer must satisfy.
pub(super) struct UserSelectSession {
    pub(super) request_id: String,
    pub(super) document_id: u64,
    pub(super) type_filter: Option<String>,
    pub(super) layer_filter: Option<String>,
    pub(super) detail: String,
    /// The pinned command-line line shown while the person picks — the
    /// prompt plus the request identity, so the screen keeps saying who is
    /// waiting for what until they answer.
    pub(super) label: String,
}

/// The pending half of a `getpoint` operation: which request it answers and
/// which document's viewport the pick must land in.
pub(super) struct UserPointSession {
    pub(super) request_id: String,
    pub(super) document_id: u64,
    /// Same pinned line as `UserSelectSession::label`.
    pub(super) label: String,
}
impl State {
    pub(super) fn new() -> Self {
        Self {
            enabled: true,
            start_enabled: true,
            ..Self::default()
        }
    }

    /// Offer a history step's entity changes to the response of the request
    /// that is running it. The `routing` flag is set only while a request is
    /// executing synchronously, so an undo someone triggers at the screen
    /// (or while an interactive request is parked) records nothing.
    pub(super) fn note_history_changes(
        &mut self,
        changes: Vec<(document::Handle, crate::scene::ChangeKind)>,
    ) {
        if self.routing {
            self.history_changes = Some(changes);
        }
    }

    pub(super) fn take_history_changes(
        &mut self,
    ) -> Option<Vec<(document::Handle, crate::scene::ChangeKind)>> {
        self.history_changes.take()
    }

    /// Drop a step's account when no response consumed it, so a later
    /// request cannot inherit changes it did not make.
    pub(super) fn clear_history_changes(&mut self) {
        self.history_changes = None;
    }
}
struct Operation {
    id: String,
    request: Value,
    pending: usize,
    error_revision: u64,
    document_id: Option<u64>,
    origin_document: u64,
    document_epoch: u64,
    /// Undo depth when the request came in: the entries above it are the
    /// request's own.
    undo_depth: usize,
    result: Value,
    /// Set when an interactive request (`getpoint`/`user_select`) was answered
    /// with a cancellation, so the final status reports "cancelled".
    cancelled: bool,
    /// A failure found after the request returned (work off the UI thread):
    /// the settled answer is this failure, as the request would have
    /// answered it at once.
    failure: Option<Value>,
}
fn failure(code: &str, error: impl ToString) -> Value {
    json!({"ok":false,"status":"failed","code":code,"error":error.to_string()})
}
/// A save that needs `allow_lossy`, with what it would lose.
fn lossy_refusal(losses: &super::automation::SaveLosses) -> Value {
    let mut error = losses.refusal();
    error[..1].make_ascii_uppercase();
    let mut reply = failure("lossy_conversion_not_acknowledged", error);
    reply["dropped_on_save"] = json!(losses.dropped);
    reply["dropped_records"] = losses.records_json();
    reply["mtext_losses"] = losses.mtext_json();
    reply
}
/// `{"op":"open","name":"plan.dwg","data_base64":"…"}`: the web build has no
/// filesystem path to open, so the caller sends the file itself. `name` is
/// reduced to its file name; it labels the tab and the recent-files entry.
/// Edits that only touch a document's records, so they can address an
/// open document behind another tab (#2032). Interactive commands, input,
/// picks, view and UI actions, plotting and saving still need the tab active.
fn background_mutation(op: &str) -> bool {
    matches!(
        op,
        "set_properties"
            | "records_create"
            | "entities_create"
            | "entities_set"
            | "entities_delete"
            | "entities_transform"
            | "text_replace"
            | "xdata_set"
            | "block_define"
            | "block_delete"
            | "block_import"
            | "group_create"
            | "undo"
            | "redo"
            | "save"
    )
}

fn open_bytes_request(req: &Value) -> Result<(String, Vec<u8>), Value> {
    use base64::Engine as _;
    let name = string(req, "name")?;
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    if name.is_empty() {
        return Err(failure("invalid_request", "Missing name"));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(req["data_base64"].as_str().unwrap_or_default())
        .map_err(|e| failure("invalid_request", format!("data_base64: {e}")))?;
    if bytes.is_empty() {
        return Err(failure("invalid_request", "data_base64 is empty"));
    }
    Ok((name.to_string(), bytes))
}
/// `{"op":"font_register","file_name":"Brand-Regular.ttf","data_base64":"…"}`:
/// a host hands over a TrueType/OpenType file that text styles reference by
/// name. The web build has no font folder, so this is how such styles get
/// their real face instead of a fallback.
fn font_register_request(req: &Value) -> Result<(String, Vec<u8>), Value> {
    use base64::Engine as _;
    let name = string(req, "file_name")?;
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    if name.is_empty() {
        return Err(failure("invalid_request", "Missing file_name"));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(req["data_base64"].as_str().unwrap_or_default())
        .map_err(|e| failure("invalid_request", format!("data_base64: {e}")))?;
    if bytes.is_empty() {
        return Err(failure("invalid_request", "data_base64 is empty"));
    }
    Ok((name.to_string(), bytes))
}

fn string<'a>(req: &'a Value, key: &str) -> Result<&'a str, Value> {
    req[key]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| failure("invalid_request", format!("Missing {key}")))
}
fn handle(req: &Value) -> Result<document::Handle, Value> {
    u64::from_str_radix(string(req, "handle")?.trim_start_matches("0x"), 16)
        .map(document::Handle::new)
        .map_err(|_| failure("invalid_handle", "Expected hexadecimal handle"))
}
#[cfg(not(target_arch = "wasm32"))]
fn plugin_ids() -> Vec<String> {
    crate::plugin::external::with_manager(|m| m.ids())
}
#[cfg(target_arch = "wasm32")]
fn plugin_ids() -> Vec<String> {
    Vec::new()
}

fn point(req: &Value) -> Result<glam::DVec3, Value> {
    let values = req["point"]
        .as_array()
        .filter(|v| v.len() == 3)
        .ok_or_else(|| failure("invalid_point", "Expected three finite coordinates"))?;
    let mut p = [0.; 3];
    for (i, v) in values.iter().enumerate() {
        p[i] = v
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| failure("invalid_point", "Expected finite coordinates"))?;
    }
    Ok(glam::DVec3::from_array(p))
}

pub(super) fn xref_status_name(status: &crate::io::xref::XrefStatus) -> &'static str {
    use crate::io::xref::XrefStatus as S;
    match status {
        S::Loaded => "loaded",
        S::Recovered => "recovered",
        S::Failed => "failed",
        S::NotFound => "not_found",
        S::Unloaded => "unloaded",
        S::Deferred => "deferred",
    }
}

/// Status label for a live [`crate::io::xref_model::RefStatus`] row. The
/// palette shows the same vocabulary (`xref_manager::status_label`), so the
/// automation report and the Reference Manager can never disagree.
pub(crate) fn ref_status_name(status: crate::io::xref_model::RefStatus) -> &'static str {
    use crate::io::xref_model::RefStatus as S;
    match status {
        S::Circular => "circular",
        S::Loaded => "loaded",
        S::Unloaded => "unloaded",
        S::NotFound => "not_found",
        S::Failed => "failed",
        S::Stale => "stale",
        S::Orphaned => "orphaned",
        S::Unreferenced => "unreferenced",
    }
}

impl OpenCADStudio {
    pub(super) fn control_busy(&self) -> bool {
        self.control.pending.is_some()
    }

    /// A client's `cancel`: Esc, repeated while a command is still active.
    /// One Esc may only dismiss what sits in front of the command (an open
    /// dialog, a popup, typed text) or step a command back a level, and the
    /// client has no other way to finish the job. (#1930)
    fn control_cancel(&mut self) -> Task<Message> {
        self.control.capture_frame_pending = false;
        #[cfg(target_arch = "wasm32")]
        {
            self.control.capture_deadline = None;
        }
        if let Some(cancel) = self.control.capture_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let mut tasks = vec![self.update(Message::CommandLine(CommandLineMsg::Escape))];
        // ponytail: fixed Esc budget; covers every overlay + step-back chain
        // in the escape path today, raise it if a deeper chain appears.
        for _ in 0..8 {
            if self.tabs[self.active_tab].active_cmd.is_none() {
                break;
            }
            tasks.push(self.update(Message::CommandLine(CommandLineMsg::Escape)));
        }
        Task::batch(tasks)
    }

    /// Mirror a real selection change into the automation event stream. The
    /// plugin host already publishes the V4 selection event; automation clients
    /// need the same signal instead of polling `state`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn control_record_selection_event(&mut self, handles: &[document::Handle]) {
        let (document_id, revision) = {
            let tab = &self.tabs[self.active_tab];
            (tab.id, tab.edit_revision)
        };
        let selection: Vec<String> = handles
            .iter()
            .map(|handle| format!("{:X}", handle.value()))
            .collect();
        self.control.selection_revision = self.control.selection_revision.wrapping_add(1);
        let selection_revision = self.control.selection_revision;
        self.control.serial += 1;
        self.control.events.push_back(json!({
            "sequence": self.control.serial,
            "kind": "selection",
            "document_id": document_id,
            "revision": revision,
            "selection_revision": selection_revision,
            "selection": selection,
        }));
        while self.control.events.len() > 128 {
            self.control.events.pop_front();
        }
    }

    pub(super) fn control_state(&self) -> Value {
        let tab = &self.tabs[self.active_tab];
        let command = tab.active_cmd.as_deref().map(active_command_metadata);
        let missing_fonts = crate::io::font_repo::missing_shx_fonts(&tab.scene.session.document);
        json!({"ok":true,"protocol":1,"session_id":session_id(),"version":env!("OCS_APP_VERSION"),
            "mode":if self.windows.main_window.is_some(){"gui"}else{"headless"},"enabled":self.control.enabled,
            "read_only":self.lifecycle.read_only,"missing_fonts":missing_fonts,
            "xrefs":tab.xref_report.iter().map(|(name,path,status)|json!({"name":name,"path":path,"status":status})).collect::<Vec<_>>(),
            "document_id":tab.id,"revision":tab.edit_revision,"geometry_revision":tab.scene.epochs.geometry_epoch,"camera_revision":tab.scene.epochs.camera_generation,
            "hand_seed":format!("{:X}",tab.scene.session.document.header.handle_seed.max(tab.scene.session.document.next_handle())),
            "plugins":plugin_ids(),
            "documents":self.tabs.iter().map(|t|json!({"id":t.id,"title":t.tab_display_name(),"path":t.current_path,"dirty":t.dirty,"revision":t.edit_revision,"start":t.is_start})).collect::<Vec<_>>(),
            "clean_screen":self.clean_screen_saved.clean_screen,
            "dock":{
                "left":self.dock_ui.dock.left.iter().enumerate().map(|(index,group)|json!({"index":index,"panels":group.panels.iter().map(|id|json!({"id":format!("{:?}",id),"visible":self.dock_panel_visible(*id)})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
                "right":self.dock_ui.dock.right.iter().enumerate().map(|(index,group)|json!({"index":index,"panels":group.panels.iter().map(|id|json!({"id":format!("{:?}",id),"visible":self.dock_panel_visible(*id)})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
                "auto_hide":[self.dock_ui.dock.auto_hide.0,self.dock_ui.dock.auto_hide.1],
            },
            "plugin_panels":self.plugin_panels.iter().map(|(id,panel)|{
                let number = self.plugins.plugin_panel_by_num.iter().find_map(|(number,panel_id)| (panel_id == id).then_some(*number));
                json!({"id":id,"dock_id":number,"owner":panel.owner_plugin_id,"title":panel.def.title,"person_only":panel.def.person_only,"visible":panel.visible,"on_screen":number.map(|number|panel.visible && self.dock_panel_on_screen(crate::ui::dock::PanelId::Plugin(number))),"location":number.and_then(|number|self.dock_ui.dock.location(crate::ui::dock::PanelId::Plugin(number))).map(|(side,group)|json!({"side":format!("{:?}",side),"group":group})),"auto_collapse":number.map(|number|self.dock_ui.dock.auto_collapse(crate::ui::dock::PanelId::Plugin(number))),"fields":panel.def.controls.iter().map(|control|match control {
                    ocs_plugin_api::dialog::DialogControl::Text { id, label, default } => json!({"id":id,"kind":"Text","label":label,"value":panel.text_values.get(id).cloned().unwrap_or_else(||default.clone())}),
                    ocs_plugin_api::dialog::DialogControl::Number { id, label, .. } => json!({"id":id,"kind":"Number","label":label,"value":panel.text_values.get(id)}),
                    ocs_plugin_api::dialog::DialogControl::InfoText { text, .. } => json!({"kind":"InfoText","text":text}),
                    ocs_plugin_api::dialog::DialogControl::Button { id, label, .. } => json!({"id":id,"kind":"Button","label":label}),
                    ocs_plugin_api::dialog::DialogControl::StyledButton { id, label, style, .. } => json!({"id":id,"kind":"StyledButton","label":label,"style":style}),
                    // Structured drafts (additive): every kind also carries a
                    // `value` next to the legacy debug `kind` string so
                    // automation reads typed state without parsing Rust
                    // debug output.
                    ocs_plugin_api::dialog::DialogControl::Checkbox { id, .. } => json!({"id":id,"kind":"Checkbox","value":panel.bool_values.get(id)}),
                    ocs_plugin_api::dialog::DialogControl::ListRow { id, title, detail, note, button, tree, heads_group, .. } => json!({"id":id,"kind":"ListRow","title":title,"detail":detail,"note":note,"button":button,"depth":tree.depth,"expanded":tree.expanded,"heads_group":heads_group,"value":panel.bool_values.get(id)}),
                    ocs_plugin_api::dialog::DialogControl::Choice { id, options, .. } => {
                        let index = panel.choice_values.get(id).copied();
                        let text = index.map(|index| options.get(index).cloned().unwrap_or_default());
                        json!({"id":id,"kind":"Choice","value":{"index":index,"text":text},"options":options.iter().map(|o|o.as_str()).collect::<Vec<_>>()})
                    }
                    ocs_plugin_api::dialog::DialogControl::Color { id, .. } => json!({"id":id,"kind":"Color","value":panel.color_values.get(id)}),
                    ocs_plugin_api::dialog::DialogControl::Label { id, .. } => json!({"id":id,"kind":"Label","value":panel.text_values.get(id)}),
                    ocs_plugin_api::dialog::DialogControl::Password { id, label, default } => json!({"id":id,"kind":"Password","label":label,"value":panel.text_values.get(id).cloned().unwrap_or_else(||default.clone())}),
                    ocs_plugin_api::dialog::DialogControl::Slider { id, label, min, max, step, .. } => json!({"id":id,"kind":"Slider","label":label,"min":min,"max":max,"step":step,"value":panel.text_values.get(id)}),
                    ocs_plugin_api::dialog::DialogControl::RadioGroup { id, label, options, horizontal, .. } => {
                        let effective = panel.dynamic_choice_options.get(id).unwrap_or(options);
                        let index = panel.choice_values.get(id).copied();
                        let text = index.map(|index| effective.get(index).cloned().unwrap_or_default());
                        json!({"id":id,"kind":"RadioGroup","label":label,"horizontal":horizontal,"value":{"index":index,"text":text},"options":effective.iter().map(|o|o.as_str()).collect::<Vec<_>>()})
                    }
                    ocs_plugin_api::dialog::DialogControl::ListBox { id, label, options, multi_select, .. } => {
                        let effective = panel.dynamic_choice_options.get(id).unwrap_or(options);
                        if *multi_select {
                            let indices = panel.multi_choice_values.get(id).cloned().unwrap_or_default();
                            let texts: Vec<&str> = indices.iter().filter_map(|&i| effective.get(i).map(|s| s.as_str())).collect();
                            json!({"id":id,"kind":"ListBox","label":label,"multi_select":true,"value":{"indices":indices,"texts":texts},"options":effective.iter().map(|o|o.as_str()).collect::<Vec<_>>()})
                        } else {
                            let index = panel.choice_values.get(id).copied();
                            let text = index.map(|index| effective.get(index).cloned().unwrap_or_default());
                            json!({"id":id,"kind":"ListBox","label":label,"multi_select":false,"value":{"index":index,"text":text},"options":effective.iter().map(|o|o.as_str()).collect::<Vec<_>>()})
                        }
                    }
                    ocs_plugin_api::dialog::DialogControl::ImageButton { id, label, .. } => json!({"id":id,"kind":"ImageButton","label":label}),
                    other => json!({"kind":format!("{:?}",other)}),
                }).collect::<Vec<_>>()})
            }).collect::<Vec<_>>(),
            "selection":tab.scene.selected_handles_in_order().iter().map(|h|format!("{:X}",h.value())).collect::<Vec<_>>(),
            "selection_revision":self.control.selection_revision,
            "command":command,"command_owner_client_id":self.control.owner.as_ref().filter(|(owner_tab,_)|*owner_tab==tab.id).map(|(_,owner)|owner.clone()),"modal":self.active_modal.as_ref().map(|m|format!("{m:?}")),"plugin_dialog":self.plugins.plugin_dialog_state.as_ref().map(|dialog|json!({"title":dialog.def.title,"plugin":dialog.plugin_id,"person_only":dialog.def.person_only,"rows":dialog.def.rows,"values":dialog.collect_response_map()})),
            "tool_windows":self.tool_ui.tool_windows.iter().map(|t|format!("{:?}",t.kind)).collect::<Vec<_>>(),
            // The IFC plan settings an XATTACH or IFC2PLAN waits on, with the
            // file's storeys for the `ifc_plan` action.
            "ifc_plan":self.dialogs.import_dialogs.ifc_plan.as_ref().map(|d|json!({
                "file":d.filename,"loading":d.pending,"error":d.error,"warning":d.warning,
                "storeys":d.model.as_ref().map_or(Vec::new(),|m|m.storeys.iter().enumerate().map(|(i,s)|json!({"index":i,"name":s.name,"global_id":s.global_id,"elevation":s.elevation})).collect()),
                "storey":d.selected.as_ref().map(|c|c.index),"height":d.height,"depth":d.depth,
                "object_layers":d.model.as_ref().map(|m|m.object_layers()),
                "preview":ifc_preview_info(d),
                "rotation":d.options.rotation,
                "coordinate_units":d.coordinate_unit(),"plan_units":"m","output":format!("{:?}", d.options.output),"layers":format!("{:?}", d.options.layers),
                "placement":format!("{:?}", d.options.location),"x":d.options.x,"y":d.options.y})),
            "layout":tab.scene.session.current_layout,
            "block_editor":tab.active_block_edit
                .and_then(|index| tab.block_edits.get(index))
                .map(|session|json!({"name":session.block_name,"handle":format!("{:X}",session.br_handle.value())})),
            "ucs":tab.active_ucs.as_ref().map(|u|json!({"name":u.name,"origin":[u.origin.x,u.origin.y,u.origin.z],"x_axis":[u.x_axis.x,u.x_axis.y,u.x_axis.z],"y_axis":[u.y_axis.x,u.y_axis.y,u.y_axis.z],"elevation":u.elevation})),
            "cursor":{"world":tab.last_cursor_world.to_array(),"screen":[tab.last_cursor_screen.x,tab.last_cursor_screen.y]},
            "viewport_size":({let s=tab.scene.selection.borrow();[s.view.vp_size.0,s.view.vp_size.1]}),
            "camera":({let c=tab.scene.view_state.camera.borrow();json!({"target":c.target.to_array(),"rotation":[c.rotation.x,c.rotation.y,c.rotation.z,c.rotation.w],"distance":c.distance,"fov_y":c.fov_y,"projection":format!("{:?}",c.projection),"yaw":c.yaw,"pitch":c.pitch})}),
            "mtext_editor":self.mtext_editor.as_ref().map(|e|json!({"text":e.content.text(),"height":e.height,"style":e.style})),
            "text_editor":self.text_inline.is_some(),"event_cursor":self.control.serial,
            "operation":self.control.pending.as_ref().map(|p| &p.id),
            "transaction":tab.history.transaction.as_ref().map(|tx|json!({
                "tx_id":tx.id,
                "label":tx.label,
                "document_id":tx.document_id,
                "client_id":tx.client,
                "undo_depth":tx.undo_depth,
                "elapsed_ms":tx.started.elapsed().as_millis() as u64,
            })),
            "capabilities":["commands","command_manifest","step_input","batch","compact_results","entity_pick","structure_pick","selection","user_select","properties","records","record_schemas","record_filters","atomic_record_updates","layers","history","checkpoints","transactions","documents","events","capture","viewport_capture","measure","spatial_query","audit","verified_save","explicit_save_version"]
        })
    }

    pub(super) fn control_request(&mut self, req: Value) -> (Value, Task<Message>) {
        // A test build checks that a change of the drawing has an undo step.
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let undo_guard =
            crate::app::update::undo_record_guard::begin_request(self, "control", &req);
        let response = self.control_request_unguarded(req);
        #[cfg(all(test, not(target_arch = "wasm32")))]
        crate::app::update::undo_record_guard::end(self, undo_guard);
        #[cfg(not(target_arch = "wasm32"))]
        self.publish_command_state();
        response
    }

    fn control_request_unguarded(&mut self, req: Value) -> (Value, Task<Message>) {
        // First control contact marks the session automated (#1349): a
        // DonationPrompt that is still queued (not yet shown) is dropped so
        // automation never waits behind it, and `queue_startup_prompts`
        // stops queueing one. A prompt already on screen stays — a human
        // may be reading it; clients close it with `close_modal`.
        self.note_automation_contact();
        let op = req["op"].as_str().unwrap_or("");
        self.expire_open_transaction();
        let query = Self::is_query_op(op);
        #[cfg(target_arch = "wasm32")]
        let query_blocked = crate::io::host_bridge::is_embed_mode() && !self.control.enabled;
        #[cfg(not(target_arch = "wasm32"))]
        let query_blocked = false;
        if (!query || query_blocked) && !self.control.enabled {
            return (
                failure("disabled", "Automation is stopped. Enable it in OCS."),
                Task::none(),
            );
        }
        if let Some(refusal) = Self::session_refusal(&req) {
            return (refusal, Task::none());
        }
        if op == "hello" || op == "state" {
            return (self.control_state(), Task::none());
        }
        if op == "operation" {
            return (self.control_operation_status(&req), Task::none());
        }
        if op == "events" {
            let cursor = req["after"].as_u64().unwrap_or(0);
            return (
                json!({"ok":true,"cursor":self.control.serial,"resync":self.control.events.front().is_some_and(|e|cursor+1<e["sequence"].as_u64().unwrap_or(0)),"events":self.control.events.iter().filter(|e|e["sequence"].as_u64().unwrap_or(0)>cursor).collect::<Vec<_>>()}),
                Task::none(),
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        if op == "tools" {
            return (
                json!({
                    "ok": true,
                    "status": "completed",
                    "tools": crate::mcp::tool_definitions(),
                    "instructions": crate::mcp::INSTRUCTIONS
                }),
                Task::none(),
            );
        }
        if op == "commands" {
            return (self.control_command_list(&req), Task::none());
        }
        if op == "plugins" {
            return self.control_plugins();
        }
        if op == "cui" {
            return (self.control_cui(&req), Task::none());
        }
        let id = if query {
            String::new()
        } else {
            match self.claim_request_id(&req, op) {
                Ok(id) => id,
                Err(answer) => return answer,
            }
        };
        if let Some(id) = req["document_id"].as_u64() {
            if !self.tabs.iter().any(|t| t.id == id) {
                return (
                    failure("document_closed", "Document no longer exists"),
                    Task::none(),
                );
            }
            if self.tabs[self.active_tab].id != id
                && !matches!(
                    op,
                    "activate" | "switch_document" | "close" | "entities_copy_to"
                )
            {
                let background_capture =
                    op == "capture" && offscreen_capture::is_offscreen_capture(&req);
                if req["active_only"].as_bool() == Some(true)
                    || !query && !background_mutation(op) && !background_capture
                {
                    return (
                        failure(
                            "document_not_active",
                            "This operation needs the document's tab active; activate it first",
                        ),
                        Task::none(),
                    );
                }
                return self.control_request_in_background(id, req);
            }
        // Interactive requests operate on the active tab by definition, so
        // a client may omit document_id (the GUI-hosted REST channel does).
        } else if !query
            && !matches!(
                op,
                "new"
                    | "open"
                    | "font_register"
                    | "stop"
                    | "user_select"
                    | "getpoint"
                    | "plugin_panel_action"
            )
        {
            return (
                failure("document_required", "Read state and supply document_id"),
                Task::none(),
            );
        }
        let tab = &self.tabs[self.active_tab];
        if req["revision"]
            .as_u64()
            .is_some_and(|v| v != tab.edit_revision)
            || req["geometry_revision"]
                .as_u64()
                .is_some_and(|v| v != tab.scene.epochs.geometry_epoch)
            || req["camera_revision"]
                .as_u64()
                .is_some_and(|v| v != tab.scene.epochs.camera_generation)
        {
            return (
                json!({"ok":false,"status":"failed","code":"stale_state","error":"Nothing ran. Read state (ocs_read op state) and retry, omitting revision or using state.revision","state":self.control_state()}),
                Task::none(),
            );
        }
        if query {
            let response = self.control_read(op, &req);
            return (response, Task::none());
        }
        let client = req["client_id"].as_str().unwrap_or("default").to_owned();
        if let Some(refusal) =
            self.transaction_request_refusal(op, query, &client, &req)
        {
            return (refusal, Task::none());
        }
        if let Some(refusal) = self.command_refusal(op, &req, &client) {
            return (refusal, Task::none());
        }
        self.run_control_request(id, &req, client)
    }

    /// Drops the start-up questions once a client drives the session.
    fn note_automation_contact(&mut self) {
        if !self.control.automation_seen && self.control.enabled {
            self.control.automation_seen = true;
            if !self.dialog_open(super::ModalKind::DonationPrompt) {
                self.pending.pending_startup_modals
                    .retain(|kind| kind != &super::ModalKind::DonationPrompt);
            }
            if !self.dialog_open(super::ModalKind::AssocPrompt) {
                self.pending.pending_startup_modals
                    .retain(|kind| kind != &super::ModalKind::AssocPrompt);
            }
        }
    }

    /// Whether `op` only reads: it needs no `request_id` and is not recorded.
    fn is_query_op(op: &str) -> bool {
        matches!(
            op,
            "state"
                | "hello"
                | "operation"
                | "events"
                | "commands"
                | "properties"
                | "measure"
                | "takeoff"
                | "check_clearances"
                | "snap"
                | "grips"
                | "query"
                | "civil_station_offset"
                | "civil_surface_stats"
                | "civil_surface_mesh"
                | "list_objects"
                | "get_object"
                | "records"
                | "record_schema"
                | "capabilities"
                | "tools"
                | "entities"
                | "layers"
                | "layouts"
                | "xrefs"
                | "ifc_elements"
                | "ifc_semantics"
                | "page_setup_get"
                | "header"
                | "history"
                | "checkpoint_list"
                | "xdata_get"
                | "get_selection"
                | "audit"
                | "text_search"
                | "text_audit"
                | "blocks"
                | "block_instances"
                | "cad_get_blocks"
                | "cad_extract_block_instances"
                | "keytips"
                | "design_center"
                | "plugins"
                | "cui"
                | "plugin_panels"
                | "plugin_ops"
                | "plugin_commands"
                | "plugin_wait"
        )
    }

    /// Why a request made for another protocol or session is not run.
    fn session_refusal(req: &Value) -> Option<Value> {
        if req["protocol"].as_u64().is_some_and(|v| v != 1) {
            return Some(failure("protocol_mismatch", "Protocol 1 required"));
        }
        if req["session_id"]
            .as_str()
            .is_some_and(|v| v != session_id())
        {
            return Some(failure(
                "session_changed",
                "Reconnect; do not replay mutations in a new session",
            ));
        }
        None
    }

    /// How the request `request_id` stands.
    fn control_operation_status(&self, req: &Value) -> Value {
        let id = req["request_id"].as_str().unwrap_or("");
        if let Some(p) = self.control.pending.as_ref().filter(|p| p.id == id) {
            json!({"ok":true,"status":"running","request_id":p.id})
        } else {
            self.control
                .completed
                .iter()
                .find(|(i, _, _)| i == id)
                .map(|(_, _, r)| r.clone())
                .unwrap_or_else(|| {
                    failure(
                        "unknown_operation",
                        "Operation absent or expired; do not automatically replay",
                    )
                })
        }
    }

    /// The commands, or what is known of the one named.
    fn control_command_list(&self, req: &Value) -> Value {
        let mut names: Vec<String> = crate::app::commands::command_names()
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        names.extend(self.command_line.dynamic_commands.iter().cloned());
        names.sort_unstable();
        names.dedup();
        if let Some(requested) = req["name"].as_str() {
            let Some(name) = names
                .iter()
                .find(|name| name.eq_ignore_ascii_case(requested))
            else {
                return failure(
                    "unknown_command",
                    format!(
                        "Unknown command {requested}; call commands without name to list commands"
                    ),
                );
            };
            return json!({
                "ok":true,
                "command":{
                    "name":name,
                    "category":command_category(name),
                    "preconditions":{
                        "document":true,
                        "selection":command_selection_policy(name)
                    },
                    "batch":{
                        "op":"run",
                        "syntax":"Command name followed by prompt answers separated by spaces. Points use x,y or x,y,z; options use their token.",
                        "examples":command_examples(name)
                    },
                    "interactive":{
                        "op":"start",
                        "request":{"op":"start","cmd":name},
                        "next":"Follow state.command.accepts, options and input_example after every step."
                    },
                    "completion":"completed is final; waiting_input requires another input step; failed includes the reason."
                }
            });
        }
        if let Some(search) = req["search"].as_str().filter(|search| !search.is_empty()) {
            let search = search.to_ascii_uppercase();
            names.retain(|name| name.contains(&search));
        }
        let count = names.len();
        let offset = req["offset"].as_u64().unwrap_or(0) as usize;
        let limit = req["limit"].as_u64().unwrap_or(200).min(1000) as usize;
        let commands: Vec<String> = names.into_iter().skip(offset).take(limit).collect();
        json!({
            "ok":true,"count":count,"returned":commands.len(),
            "next_offset":(offset + commands.len() < count).then_some(offset + commands.len()),
            "commands":commands,"actions":actions::NAMES,
            "detail_parameters":{"name":"LINE"},"search_parameter":{"search":"LINE"},
            "guidance":"Request one command by name for batch examples and interactive input guidance."
        })
    }

    /// The id of a request that may run now, or the answer to one that ran
    /// already, runs still, or finds another one running.
    fn claim_request_id(
        &mut self,
        req: &Value,
        op: &str,
    ) -> Result<String, (Value, Task<Message>)> {
        let id = match string(req, "request_id") {
            Ok(v) if v.len() <= 128 => v.to_owned(),
            _ => {
                return Err((
                    failure(
                        "request_id_required",
                        "Supply a unique request_id (maximum 128 bytes)",
                    ),
                    Task::none(),
                ));
            }
        };
        if let Some((_, old, result)) = self.control.completed.iter().find(|(i, _, _)| i == &id)
        {
            return Err((
                if old == req {
                    result.clone()
                } else {
                    failure(
                        "request_id_reused",
                        format!(
                            "Request payload changed for request_id '{id}'; generate a new unique request_id or resend the original payload",
                        ),
                    )
                },
                Task::none(),
            ));
        }
        if let Some(p) = &self.control.pending {
            // `cancel` is a reference to the pending request, not a
            // replay of its payload. It must reach the interactive cancel
            // branch below even when it uses the same request_id.
            if p.id == id && op != "cancel" {
                return Err((
                    if p.request == *req {
                        json!({"ok":true,"status":"running","request_id":id})
                    } else {
                        failure(
                            "request_id_reused",
                            format!(
                                "Request payload changed for request_id '{id}'; generate a new unique request_id or resend the original payload",
                            ),
                        )
                    },
                    Task::none(),
                ));
            }
            // An interactive request (`user_select`/`getpoint`) outlives
            // normal request handling — it only ends when the person
            // answers. Let a client retract it with `cancel` instead of
            // waiting for their Escape.
            let pending_op = p.request["op"].as_str().unwrap_or("").to_owned();
            let pending_id = p.id.clone();
            if op == "cancel" && matches!(pending_op.as_str(), "user_select" | "getpoint") {
                if pending_op == "getpoint" {
                    self.resolve_get_point(None);
                } else {
                    self.resolve_user_select(false);
                }
                let response = self
                    .control
                    .completed
                    .iter()
                    .find(|(i, _, _)| *i == pending_id)
                    .map(|(_, _, r)| r.clone());
                return Err((
                    response
                        .unwrap_or_else(|| failure("busy", "Wait for the running operation")),
                    Task::none(),
                ));
            }
            // Any other request settles once the work it started reports
            // back. When that never happens (a save or open whose result
            // never arrives) the bridge would stay busy until the app is
            // killed, so `cancel` ends the active command and closes the
            // request as cancelled. (#1801)
            if op == "cancel" {
                let task = self.control_cancel();
                if let Some(p) = self.control.pending.as_mut() {
                    p.cancelled = true;
                    p.pending = 0;
                }
                self.control_settle_inner(true);
                let response = self
                    .control
                    .completed
                    .iter()
                    .find(|(i, _, _)| *i == pending_id)
                    .map(|(_, _, r)| r.clone());
                return Err((
                    response
                        .unwrap_or_else(|| failure("busy", "Wait for the running operation")),
                    task,
                ));
            }
            return Err((
                failure("busy", "Wait for the running operation"),
                Task::none(),
            ));
        }
        Ok(id)
    }

    /// Answers a request that only reads the drawing.
    fn control_read(&mut self, op: &str, req: &Value) -> Value {
        match op {
            "properties" => self.control_properties(),
            "measure" => self.control_measure(req),
            "takeoff" => self.control_takeoff(req),
            "check_clearances" => self.control_check_clearances(req),
            "measure_text" => self.control_measure_text(req),
            // The object snap a cursor over `point` (world) would get;
            // `from` is the base for perpendicular and tangent.
            "snap" => 'snap: {
                let p = &req["point"];
                let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) else {
                    break 'snap failure("invalid_point", "point must be [x, y] or [x, y, z]");
                };
                let world = glam::DVec3::new(x, y, p[2].as_f64().unwrap_or(0.0));
                let from = req["from"].as_array().map(|f| {
                    glam::DVec3::new(
                        f.first().and_then(|v| v.as_f64()).unwrap_or(0.0),
                        f.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0),
                        f.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0),
                    )
                });
                let i = self.active_tab;
                // A snap answers for a point the pointer can stand on.
                // Projected off the canvas, the aperture test runs against
                // a pixel that no cursor can occupy and can answer with a
                // snap somewhere else, so the query is refused instead.
                let off_screen = {
                    let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
                    if vw <= 1.0 || vh <= 1.0 {
                        false
                    } else {
                        let (edit_cam, tile) = self.snap_query_frame(i, (vw, vh));
                        let bounds = iced::Rectangle {
                            x: 0.0,
                            y: 0.0,
                            width: tile.width,
                            height: tile.height,
                        };
                        let scene = &self.tabs[i].scene;
                        let sheet_cam = scene.view_state.camera.borrow();
                        edit_cam.as_ref().unwrap_or(&sheet_cam)
                            .project(world, bounds)
                            .is_none_or(|p| {
                                p.x < 0.0
                                    || p.y < 0.0
                                    || p.x > bounds.width
                                    || p.y > bounds.height
                                    || p.x + tile.x < 0.0
                                    || p.y + tile.y < 0.0
                                    || p.x + tile.x > vw
                                    || p.y + tile.y > vh
                            })
                    }
                };
                if off_screen {
                    json!({"ok":true,"snap":null,"reason":"point_outside_viewport"})
                } else {
                    match self.snap_query(i, world, from, None) {
                        Some(hit) => {
                            json!({"ok":true,"snap":format!("{:?}", hit.snap_type),"world":[hit.world.x,hit.world.y,hit.world.z]})
                        }
                        None => json!({"ok":true,"snap":null}),
                    }
                }
            }
            "grips" => self.control_grips(),
            "design_center" => self.control_design_center(),
            "keytips" => self
                .ribbon
                .keytips_json(req["detail"].as_str() == Some("full")),
            "xdata_get" => self.xdata_read(req),
            "get_selection" => self.control_get_selection(),
            "text_search" => self.control_text_search(req).unwrap_or_else(|e| e),
            "text_audit" => self.control_text_audit(req).unwrap_or_else(|e| e),
            "blocks" | "block_instances" | "cad_get_blocks" | "cad_extract_block_instances" => {
                self.control_blocks(req).unwrap_or_else(|e| e)
            }
            "history" => {
                json!({"ok":true,"entries":self.command_line.history.iter().map(|e|json!({"kind":format!("{:?}",e.kind),"text":e.text})).collect::<Vec<_>>()})
            }
            "checkpoint_list" => self.control_checkpoint_list(),
            _ => self.automation_op_inner(&req.to_string()),
        }
    }

    /// Why a request does not run next to the active command, on the start page
    /// or over a selection that changed.
    fn command_refusal(&self, op: &str, req: &Value, client: &str) -> Option<Value> {
        let tab = &self.tabs[self.active_tab];
        // The attribute form an attributed insertion raises is modal, and the
        // command it parked waits for those answers, so they reach it through
        // the action surface while that command is still the active one. The
        // form covers the whole app, so any client may answer it, as any client
        // may answer the dialogs the same guard has always let through.
        let answers_attribute_form = op == "action"
            && self.dialog_open(crate::app::ModalKind::InsertAttributes)
            && matches!(
                req["name"].as_str(),
                Some("dialog_answer")
                    | Some("dialog_page")
                    | Some("dialog_ok")
                    | Some("dialog_cancel")
                    | Some("close_modal")
            );
        // Another client's command ends only on an explicit `force`; a command
        // the user holds stays cancellable, as Esc is (#2484).
        let cancels_foreign_command = op == "cancel"
            && req["force"].as_bool() != Some(true)
            && self
                .control
                .owner
                .as_ref()
                .is_some_and(|(owner_tab, owner)| *owner_tab == tab.id && owner != client);
        let offscreen_capture_req =
            op == "capture" && offscreen_capture::is_offscreen_capture(req);
        if tab.active_cmd.is_some()
            && !offscreen_capture_req
            && (cancels_foreign_command
                || (self.control.owner.as_ref() != Some(&(tab.id, client.to_owned()))
                    || matches!(
                        op,
                        "run" | "script_run" | "command" | "start" | "new" | "open" | "activate" | "switch_document"
                    ))
                    && op != "cancel"
                    && !answers_attribute_form)
        {
            // Say who holds the command: the client that started it, or the
            // user (no client) when it was started or taken over in the window.
            let mut busy = failure("command_busy", "An interactive command is already active");
            busy["command"] = json!(tab.active_cmd.as_ref().map(|command| command.name()));
            busy["document_id"] = json!(tab.id);
            busy["owner_client_id"] = json!(self
                .control
                .owner
                .as_ref()
                .filter(|(owner_tab, _)| *owner_tab == tab.id)
                .map(|(_, owner)| owner.clone()));
            return Some(busy);
        }
        if (matches!(op, "run" | "script_run" | "command" | "start" | "input")
            || offscreen_capture_req)
            && tab.is_start
        {
            return Some(failure("no_document", "Create or open a drawing first"));
        }
        if let Some(expected) = req["selection"].as_array() {
            let actual: Vec<Value> = tab
                .scene
                .selected_handles_in_order()
                .iter()
                .map(|h| json!(format!("{:X}", h.value())))
                .collect();
            if &actual != expected {
                return Some(failure(
                    "selection_changed",
                    "Read state and confirm the current selection",
                ));
            }
        }
        None
    }

    /// Runs a request that passed every check and answers it, or says that it is
    /// accepted when its work goes on.
    fn run_control_request(
        &mut self,
        id: String,
        req: &Value,
        client: String,
    ) -> (Value, Task<Message>) {
        let op = req["op"].as_str().unwrap_or("");
        let offscreen_capture_req =
            op == "capture" && offscreen_capture::is_offscreen_capture(req);
        let tab = &self.tabs[self.active_tab];
        let doc = if matches!(op, "new" | "open" | "activate" | "switch_document") {
            None
        } else {
            Some(tab.id)
        };
        self.control.clear_history_changes();
        self.control.pending = Some(Operation {
            id: id.clone(),
            request: req.clone(),
            pending: 1,
            error_revision: self.command_line.error_revision,
            document_id: doc,
            origin_document: tab.id,
            document_epoch: tab.scene.epochs.document_epoch(),
            undo_depth: tab.history.undo_stack.len(),
            result: json!({}),
            cancelled: false,
            failure: None,
        });
        self.control.routing = true;
        let action = self.control_action(req);
        self.control.routing = false;
        // Any request may move the selection (`select`, `click`, `grip_drag`, a
        // command that picks for itself), so the client's staleness counter has
        // to be maintained on this shared boundary too. The publisher's
        // fingerprint guard keeps a request that touched nothing from minting a
        // revision of its own.
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_selection_changed();
        let task = match action {
            Ok(t) => t,
            Err(error) => {
                self.control.pending.take();
                return (error, Task::none());
            }
        };
        if !offscreen_capture_req && self.tabs[self.active_tab].active_cmd.is_some() {
            self.control.owner = Some((self.tabs[self.active_tab].id, client));
        }
        // A command line may leave another drawing current too (NEW, QNEW).
        if matches!(
            op,
            "new" | "activate" | "switch_document" | "dgn_import" | "run" | "start"
        ) && self
                .control
                .pending
                .as_ref()
                .is_some_and(|pending| pending.origin_document != self.tabs[self.active_tab].id)
        {
            if let Some(pending) = self.control.pending.as_mut() {
                pending.document_id = Some(self.tabs[self.active_tab].id);
            }
        }
        self.finish_all_pending_history();
        let task = self.control_track(task);
        if let Some(p) = self.control.pending.as_mut() {
            // Interactive requests hold their slot open on purpose: the
            // counter stays at one so settle keeps returning `running` until
            // the person at the screen answers and the resolver zeroes it.
            // `capture` is parked the same way until the next drawn frame.
            let parked = matches!(p.request["op"].as_str(), Some("user_select" | "getpoint"))
                || (p.request["op"].as_str() == Some("capture")
                    && self.control.capture_frame_pending);
            if !parked {
                p.pending -= 1;
            }
        }
        self.control_settle();
        let response = self
            .control
            .completed
            .iter()
            .find(|(i, _, _)| i == &id)
            .map(|(_, _, r)| r.clone())
            .unwrap_or_else(|| json!({"ok":true,"status":"accepted","request_id":id}));
        (response, task)
    }

    /// What the undo entries above `depth` added, changed and removed: the
    /// request's changes when a whole rebuild in between leaves the
    /// geometry journal unable to name them (#5334).
    fn undo_entity_changes_since(
        &self,
        depth: usize,
    ) -> Option<Vec<(document::Handle, crate::scene::ChangeKind)>> {
        use crate::app::tab_document::HistorySnapshot;
        use crate::scene::ChangeKind;
        let stack = &self.tabs[self.active_tab].history.undo_stack;
        let mut changes = Vec::new();
        for snapshot in stack.get(depth..).filter(|entries| !entries.is_empty())? {
            let HistorySnapshot::Delta(delta) = snapshot else {
                return None;
            };
            changes.extend(delta.entities.iter().map(|(handle, before, after)| {
                let kind = match (before, after) {
                    (None, _) => ChangeKind::Added,
                    (_, None) => ChangeKind::Removed,
                    _ => ChangeKind::Modified,
                };
                (*handle, kind)
            }));
        }
        Some(crate::app::history::net_entity_changes(&changes))
    }

    /// Serve a read or semantic edit addressed to an open document that is
    /// not the visible tab (#2032): the request runs against that document's
    /// live scene (its undo history, revision and dirty state), and the
    /// visible tab, its command, selection and camera stay as they were. The
    /// document is only made current for the duration of this call, so the
    /// GUI never draws it.
    fn control_request_in_background(&mut self, id: u64, req: Value) -> (Value, Task<Message>) {
        let visible = self.tabs[self.active_tab].id;
        let Some(target) = self.tabs.iter().position(|t| t.id == id) else {
            return (
                failure("document_closed", "Document no longer exists"),
                Task::none(),
            );
        };
        self.active_tab = target;
        let (response, task) = self.control_request(req);
        if let Some(index) = self.tabs.iter().position(|t| t.id == visible) {
            self.active_tab = index;
        }
        // Panels the edit refreshed follow the visible document again.
        self.refresh_properties();
        self.sync_ribbon_layers();
        self.sync_ribbon_styles();
        (response, task)
    }

    fn control_action(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        Ok(match req["op"].as_str().unwrap_or("") {
            "new" => self.action_new(req, i)?,
            "open" if req.get("data_base64").is_some() => self.action_open_bytes(req)?,
            "open" => self.update(Message::FileOpen(FileOpenMsg::OpenExternal(std::path::PathBuf::from(string(
                req, "path",
            )?)))),
            "font_register" => self.action_font_register(req)?,
            "activate" | "switch_document" => self.action_activate(req)?,
            // `"chain": false` runs one command per call, as the headless
            // `run` does: words the command did not take are reported
            // unconsumed instead of starting the next command. The MCP
            // adapter sends it in managed mode (`ocs_mcp::mcp_managed`).
            "run" if req["chain"].as_bool() == Some(false) => {
                let cmd = string(req, "cmd")?;
                self.refuse_internal_start(cmd)?;
                self.run_one_command_line(cmd)
            }
            "run" => {
                let cmd = string(req, "cmd")?;
                self.refuse_internal_start(cmd)?;
                self.run_command_line(cmd)
            }
            "script_run" => self.control_script_run(req)?,
            "command" => {
                self.refuse_internal_step(string(req, "name")?)?;
                self.control_command(req)?
            }
            "start" => {
                let cmd = string(req, "cmd")?;
                self.refuse_internal_step(cmd)?;
                self.dispatch_command(cmd)
            }
            "input" => self.action_input(req, i)?,
            "cancel" => self.control_cancel(),
            "undo" => self.update(Message::History(HistoryMsg::Undo)),
            "redo" => self.update(Message::History(HistoryMsg::Redo)),
            "tx_begin" => {
                self.control_tx_begin(req)?;
                Task::none()
            }
            "tx_commit" => {
                self.control_tx_commit(req)?;
                Task::none()
            }
            "tx_rollback" => {
                self.control_tx_rollback(req)?;
                Task::none()
            }
            "checkpoint_save" => {
                self.control_checkpoint_save(req)?;
                Task::none()
            }
            "checkpoint_restore" => {
                self.control_checkpoint_restore(req)?;
                Task::none()
            }
            "checkpoint_discard" => {
                self.control_checkpoint_discard(req)?;
                Task::none()
            }
            "select" => self.action_select(req, i)?,
            "property" => self.control_set_property(req)?,
            "grip_drag" => self.control_grip_drag(req)?,
            "click" => self.control_click(req)?,
            "pointer" => self.control_pointer(req)?,
            "key" => self.control_key(req)?,
            "set_properties" => self.control_set_record_properties(req)?,
            "records_create" => self.control_records_create(req)?,
            "action" => self.control_ui_action(req)?,
            "panel_input" => self.control_panel_input(req)?,
            "panel_button" => self.control_panel_button(req)?,
            "panel_action" => self.control_panel_action(req)?,
            // The surface facade's activation rides the same route as the GUI
            // gesture; the control envelope owns request_id idempotency.
            "plugin_panel_action" => self.action_plugin_panel(req)?,
            #[cfg(not(target_arch = "wasm32"))]
            "embed_image" => self.control_embed_image(req)?,
            "dgn_import" => self.control_dgn_import(req)?,
            #[cfg(not(target_arch = "wasm32"))]
            "wblock" => self.control_wblock(req)?,
            #[cfg(not(target_arch = "wasm32"))]
            "plot" => self.control_plot(req)?,
            "entities_create" => self.control_entities_create(req)?,
            "entities_set" => self.control_entities_set(req)?,
            "xref_source_register" => self.control_xref_source_register(req)?,
            "xref_reload" => self.control_xref_reload(req)?,
            "xref_unload" => self.control_xref_unload(req)?,
            "xref_detach" => self.control_xref_detach(req)?,
            "xref_bind" => self.control_xref_bind(req)?,
            "xref_set_path" => self.control_xref_set_path(req)?,
            "xref_set_type" => self.control_xref_set_type(req)?,
            "entities_delete" => self.control_entities_delete(req)?,
            "clip" => {
                let result = self
                    .control_clip(req)
                    .map_err(|error| failure("invalid_request", error))?;
                self.set_control_result(result);
                Task::none()
            }
            "entities_transform" => self.control_entities_transform(req)?,
            "node_graph" => self.control_node_graph(req)?,
            "entities_copy_to" => self.control_entities_copy_to(req)?,
            "text_replace" => self.control_text_replace(req)?,
            "xdata_set" => self.control_xdata_set(req)?,
            "block_define" => self.control_block_define(req)?,
            "block_delete" => self.control_block_delete(req)?,
            #[cfg(not(target_arch = "wasm32"))]
            "block_import" => self.control_block_import(req)?,
            "group_create" => self.control_group_create(req)?,
            "selection_set_save" => self.control_selection_set_save(req)?,
            "selection_set_load" => self.control_selection_set_load(req)?,
            "user_select" => self.control_user_select(req)?,
            "getpoint" => self.control_getpoint(req)?,
            "close" => self.control_close(req)?,
            "sysvar" => self.control_sysvar(req)?,
            #[cfg(not(target_arch = "wasm32"))]
            "plugin_call" => self.control_plugin_call(req)?,
            #[cfg(not(target_arch = "wasm32"))]
            "plugin_reload" => self.control_plugin_reload(req)?,
            "layout_create" => self.control_layout_create(req)?,
            "layout_rename" => self.control_layout_rename(req)?,
            "layout_activate" => self.control_layout_activate(req)?,
            "layout_delete" => self.control_layout_delete(req)?,
            "page_setup_set" => self.control_page_setup_set(req)?,
            "viewport_create" => self.control_viewport_create(req)?,
            "draworder" => self.control_draworder(req)?,
            "file_identity" => self.control_file_identity(req)?,
            #[cfg(not(target_arch = "wasm32"))]
            "view_focus" => self.control_view_focus(req)?,
            #[cfg(not(target_arch = "wasm32"))]
            "save" => self.action_save(req, i)?,
            #[cfg(target_arch = "wasm32")]
            "save" => self.action_save(req, i)?,
            #[cfg(not(target_arch = "wasm32"))]
            "save_verified" => self.action_save_verified(req)?,
            "capture" => self.action_capture(req)?,
            "stop" => {
                self.control.enabled = false;
                Task::none()
            }
            _ => return Err(failure("unknown_operation", "Unknown operation")),
        })
    }

    /// Shows the open document `document_id`.
    fn action_activate(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self
            .tabs
            .iter()
            .position(|t| Some(t.id) == req["document_id"].as_u64())
            .ok_or_else(|| failure("document_closed", "Document absent"))?;
        Ok(self.update(Message::Tab(TabMsg::Switch(i))))
    }

    /// Presses or changes a control of a plugin panel.
    fn action_plugin_panel(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let result = self.automation_op_inner(&req.to_string());
        if result["ok"] != true {
            return Err(result);
        }
        self.set_control_result(result);
        Ok(Task::none())
    }

    /// Saves, reads the file back and compares.
    #[cfg(not(target_arch = "wasm32"))]
    fn action_save_verified(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        if let Some(refusal) = self.read_only_save_refusal() {
            return Err(refusal);
        }
        let result = self.save_verified_request(req)?;
        self.set_control_result(result);
        Ok(Task::none())
    }

    /// Saves the drawing, or a copy in another place or version.
    #[cfg(not(target_arch = "wasm32"))]
    fn action_save(&mut self, req: &Value, i: usize) -> Result<Task<Message>, Value> {
        if let Some(refusal) = self.read_only_save_refusal() {
            return Err(refusal);
        }
        if self.tabs[i].block_test.is_some() {
            return Err(failure(
                "temporary_document",
                "Test Block is temporary and cannot be saved",
            ));
        }
        let path = req["path"]
            .as_str()
            .map(std::path::PathBuf::from)
            .or_else(|| self.tabs[i].current_path.clone())
            .ok_or_else(|| failure("path_required", "Supply a save path"))?;
        let destination_is_current = self.tabs[i]
            .current_path
            .as_deref()
            .is_some_and(|current| super::update::native_paths_match(current, &path));
        // Keep the document's logical reference base for a current
        // file reached through another spelling. The writer resolves
        // its physical destination without moving the document.
        let path = match self.tabs[i].current_path.as_ref() {
            Some(current) if destination_is_current => current.clone(),
            _ => path,
        };
        let require_new_destination =
            !destination_is_current && req["overwrite"].as_bool() != Some(true);
        if require_new_destination && path.exists() {
            return Err(failure(
                "destination_exists",
                "Destination exists; set overwrite=true to replace a different file",
            ));
        }
        let default_is_dxf = crate::io::source_is_dxf(
            self.tabs[i].current_path.as_deref(),
            &self.tabs[i].scene.session.document,
        );
        let (version, is_dxf) = super::automation::requested_save_target(
            req,
            self.tabs[i].scene.session.document.version,
            default_is_dxf,
            Some(&path),
        )
        .map_err(|error| failure("invalid_target", error))?;
        let losses = super::automation::SaveLosses::of(
            &self.tabs[i].scene.session.document,
            version,
            is_dxf,
        );
        let dropped = losses.dropped;
        if !losses.lossless() && req["allow_lossy"].as_bool() != Some(true) {
            return Err(lossy_refusal(&losses));
        }
        self.set_control_result(json!({
            "saved":path,
            "target_format":super::automation::source_format(Some(&path), is_dxf),
            "target_version":format!("{version:?}"),"dropped_on_save":dropped,
            "dropped_records":losses.records_json(),
            "mtext_losses":losses.mtext_json(),
        }));
        Ok(if self.windows.main_window.is_none() {
            self.save_tab_synchronously_protected_as(
                i,
                path,
                version,
                true,
                require_new_destination,
            )
            .map_err(|e| failure("save_failed", e))?;
            Task::none()
        } else {
            self.prepare_native_save(i);
            // allow_lossy already acknowledged the drawing properties a
            // DWG/DXF version drops; a script must not be stopped by that
            // warning. Converter losses keep their own confirmation.
            let converter = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| ocs_save::external_format(e).is_some());
            self.save_warnings.conversion_loss_allowed =
                !converter && req["allow_lossy"].as_bool() == Some(true);
            self.queue_native_save(
                i,
                crate::app::NativeSave {
                    path,
                    version,
                    purpose: if require_new_destination {
                        super::SavePurpose::SaveAsNew
                    } else {
                        super::SavePurpose::SaveAs
                    },
                    continuation: super::SaveContinuation::None,
                    set_current_path: true,
                    check_external_change: true,
                },
            )
        })
    }

    /// Web: no filesystem path; the drawing comes back in the reply.
    #[cfg(target_arch = "wasm32")]
    fn action_save(&mut self, req: &Value, i: usize) -> Result<Task<Message>, Value> {
        if let Some(refusal) = self.read_only_save_refusal() {
            return Err(refusal);
        }
        if self.tabs[i].block_test.is_some() {
            return Err(failure(
                "temporary_document",
                "Test Block is temporary and cannot be saved",
            ));
        }
        use base64::Engine as _;
        let default_is_dxf = crate::io::source_is_dxf(None, &self.tabs[i].scene.session.document);
        let (version, is_dxf) = super::automation::requested_save_target(
            req,
            self.tabs[i].scene.session.document.version,
            default_is_dxf,
            None,
        )
        .map_err(|error| failure("invalid_target", error))?;
        let losses = super::automation::SaveLosses::of(
            &self.tabs[i].scene.session.document,
            version,
            is_dxf,
        );
        let dropped = losses.dropped;
        if !losses.lossless() && req["allow_lossy"].as_bool() != Some(true) {
            return Err(lossy_refusal(&losses));
        }
        let ext = if is_dxf { "dxf" } else { "dwg" };
        if let Some(session) = &self.tabs[i].ifccad_session {
            session
                .check_destination(&self.tabs[i].scene.session.document, ext)
                .map_err(|error| failure("save_failed", error))?;
        }
        self.sync_view_state_for_save(i);
        super::update::util::sync_annotation_scale_header(&mut self.tabs[i].scene);
        self.stamp_header_sysvars(i);
        self.sync_solid_models_for_save(i);
        self.tabs[i].scene.sync_native_parametric_graph();
        let bytes = crate::io::save_to_bytes(&self.tabs[i].scene.session.document, ext, version)
            .map_err(|error| failure("save_failed", error))?;
        self.tabs[i].dirty = false;
        let name = req["name"].as_str().filter(|name| !name.is_empty());
        let name = name.map_or_else(|| format!("drawing.{ext}"), str::to_string);
        self.set_control_result(json!({
            "name": name,
            "target_format": ext,
            "target_version": format!("{version:?}"),
            "dropped_on_save": dropped,
            "mtext_losses": losses.mtext_json(),
            "bytes": bytes.len(),
            "data_base64": base64::engine::general_purpose::STANDARD.encode(&bytes),
        }));
        Ok(Task::none())
    }

    /// Starts a drawing, from a template when one is named.
    fn action_new(&mut self, req: &Value, i: usize) -> Result<Task<Message>, Value> {
        Ok(if let Some(template) = req["template"].as_str() {
            // A drawing of its own, as without a template: replacing
            // the active tab dropped an opened file and kept its
            // edit lock (#5329).
            let previous = self.tabs[i].id;
            let task = self.update(Message::Tab(TabMsg::New));
            let new_tab = self.active_tab;
            match self.apply_template(template) {
                Ok(()) => {
                    self.tabs[new_tab].dirty = false;
                    self.refresh_layer_panel();
                    self.sync_ribbon_styles();
                    self.set_control_result(json!({
                        "template": template,
                        "total": self.tabs[new_tab].scene.session.document.entities().count(),
                    }));
                    task
                }
                Err(error) => {
                    self.close_tab_at(new_tab, Some(previous), false);
                    return Err(error);
                }
            }
        } else {
            self.update(Message::Tab(TabMsg::New))
        })
    }

    /// Opens the drawing sent with the request.
    fn action_open_bytes(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let (name, bytes) = open_bytes_request(req)?;
        #[cfg(target_arch = "wasm32")]
        {
            if self.file_jobs.opening.is_some() {
                return Err(failure("busy", "Another drawing is still opening"));
            }
            Ok(self.open_web_bytes(name, bytes))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (name, bytes);
            Err(failure(
                "invalid_request",
                "data_base64 is for the web build; supply path",
            ))
        }
    }

    /// Adds the font file sent with the request.
    fn action_font_register(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let (name, bytes) = font_register_request(req)?;
        let (family, faces) =
            crate::scene::text::sysfont::register_font_file(&name, &bytes)
                .ok_or_else(|| failure("font_invalid", "data_base64 holds no font face"))?;
        // Same invalidation as a fetched web font: styles that fell
        // back while the file was missing lay out again.
        crate::scene::text::ttf_glyph::clear_fallback_cache();
        for tab in self.tabs.iter_mut() {
            tab.scene.invalidate_text_geometry_dependencies();
        }
        self.set_control_result(json!({
            "file_name": name,
            "family": family,
            "faces": faces,
        }));
        Ok(Task::none())
    }

    /// Answers the prompt of the active command.
    fn action_input(&mut self, req: &Value, i: usize) -> Result<Task<Message>, Value> {
        if self.tabs[i].active_cmd.is_none() {
            return Err(failure("no_command", "No command waiting for input"));
        }
        Ok(match string(req, "kind")? {
            "text" => self
                .feed_command(StepInput::Text(req["text"].as_str().unwrap_or("").into())),
            "token" => self.feed_active_cmd(string(req, "text")?),
            "point" => {
                let mut p = point(req)?;
                match req["space"].as_str().unwrap_or("wcs") {
                    "wcs" => {}
                    "ucs" => {
                        if let Some(u) = &self.tabs[i].active_ucs {
                            p = super::helpers::ucs_to_wcs(p, u);
                        }
                    }
                    "relative" => {
                        let base = self.point_input.last_point.ok_or_else(|| {
                            failure(
                                "no_base_point",
                                "Relative input needs a previous point",
                            )
                        })?;
                        if let Some(u) = &self.tabs[i].active_ucs {
                            p = super::helpers::ucs_rotate_vec(p, u);
                        }
                        p += base;
                    }
                    _ => return Err(failure("invalid_space", "Use wcs, ucs or relative")),
                };
                // At an object prompt the point is a pick on the object
                // there, as the same coordinate typed.
                let typed = format!("*{},{},{}", p.x, p.y, p.z);
                match self.coordinate_names_object(i, &typed).then(|| self.typed_object_pick(&typed)) {
                    Some(Some(task)) => task,
                    _ => self.feed_command(StepInput::Point(p)),
                }
            }
            "entity" | "structure" => {
                let h = handle(req)?;
                if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                    return Err(failure("entity_absent", "Unknown entity"));
                }
                let p = point(req)?;
                if req["kind"] == "structure" {
                    self.feed_command(StepInput::StructurePick(h, p))
                } else {
                    self.feed_picked_object(h, p)
                }
            }
            "selection" => {
                // `handles` hands the prompt a set directly: a
                // selection-gathering command does not have to be fed
                // through `op_select` first.
                let handles = match req["handles"].as_array() {
                    Some(list) => {
                        let mut handles = Vec::with_capacity(list.len());
                        for v in list {
                            let h = u64::from_str_radix(
                                v.as_str().unwrap_or("").trim_start_matches("0x"),
                                16,
                            )
                            .map(document::Handle::new)
                            .map_err(|_| {
                                failure("invalid_handle", "Expected hexadecimal handle")
                            })?;
                            if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                                return Err(failure(
                                    "entity_absent",
                                    format!("Entity {} does not exist", v),
                                ));
                            }
                            handles.push(h);
                        }
                        handles
                    }
                    None => self.tabs[i].scene.selected_handles_in_order(),
                };
                self.feed_command(StepInput::SelectionComplete(handles))
            }
            "enter" => self.feed_command(StepInput::Enter),
            _ => return Err(failure("invalid_input", "Unknown input kind")),
        })
    }

    /// Sets the selection.
    fn action_select(&mut self, req: &Value, i: usize) -> Result<Task<Message>, Value> {
        if let Some(hs) = req["handles"].as_array() {
            for v in hs {
                let h = u64::from_str_radix(
                    v.as_str().unwrap_or("").trim_start_matches("0x"),
                    16,
                )
                .map(document::Handle::new)
                .map_err(|_| failure("invalid_handle", "Expected hexadecimal handle"))?;
                if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                    return Err(failure(
                        "entity_absent",
                        format!("Entity {} does not exist", v),
                    ));
                }
            }
        }
        let result = self.automation_op_inner(&req.to_string());
        if result["ok"] != true {
            return Err(result);
        }
        self.refresh_properties();
        Ok(Task::none())
    }

    /// Pictures the window at its next frame, or the drawing off screen.
    fn action_capture(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        if req["view"].as_str() == Some("region")
            && req.get("bounds").and_then(Value::as_array).is_none()
        {
            return Err(failure(
                "invalid_request",
                "view region needs bounds [min_x, min_y, max_x, max_y]",
            ));
        }
        if offscreen_capture::is_offscreen_capture(req) {
            return self.control_capture_offscreen(req);
        }
        self.windows.main_window
            .ok_or_else(|| failure("gui_required", "Capture requires a GUI window"))?;
        string(req, "path")?;
        let was_minimized = crate::sys::restore_window_if_minimized();
        if was_minimized {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }

        // Optional framing / selection adjustments prior to snapshot:
        if let Some(handles) = req.get("highlight_handles").and_then(Value::as_array) {
            let hex_handles: Vec<document::Handle> = handles
                .iter()
                .filter_map(|v| v.as_str())
                .filter_map(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                .map(document::Handle::new)
                .collect();
            if !hex_handles.is_empty() {
                let scene = &mut self.tabs[self.active_tab].scene;
                scene.session.deselect_all();
                for h in hex_handles {
                    scene.select_entity(h, false);
                }
            }
        }
        if let Some(focus) = req.get("focus_handles").and_then(Value::as_array) {
            let hex_handles: Vec<document::Handle> = focus
                .iter()
                .filter_map(|v| v.as_str())
                .filter_map(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                .map(document::Handle::new)
                .collect();
            if !hex_handles.is_empty() {
                self.tabs[self.active_tab]
                    .scene
                    .zoom_to_entities(&hex_handles);
            }
        } else if let Some(bounds) = req.get("bounds").and_then(Value::as_array) {
            if bounds.len() >= 4 {
                if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                    bounds[0].as_f64(),
                    bounds[1].as_f64(),
                    bounds[2].as_f64(),
                    bounds[3].as_f64(),
                ) {
                    let p1 = glam::DVec3::new(x0, y0, 0.0);
                    let p2 = glam::DVec3::new(x1, y1, 0.0);
                    self.tabs[self.active_tab].scene.zoom_to_window(p1, p2);
                }
            }
        } else if let Some(view) = req.get("view").and_then(Value::as_str) {
            if view == "extents" {
                self.tabs[self.active_tab].scene.fit_all();
            } else if view == "selection" {
                let selected = self.tabs[self.active_tab].scene.selected_handles_in_order();
                if !selected.is_empty() {
                    self.tabs[self.active_tab].scene.zoom_to_entities(&selected);
                }
            }
        }

        // C11: do not capture in the same batch. Park until the next
        // rendered frame (or the timer fallback) so geometry changes are
        // visible rather than returning a stale frame.
        self.control.capture_frame_pending = true;
        #[cfg(target_arch = "wasm32")]
        {
            self.control.capture_deadline =
                Some(iced::time::Instant::now() + std::time::Duration::from_secs(5));
        }
        Ok(Task::none())
    }

    pub(super) fn set_control_result(&mut self, value: Value) {
        if let Some(operation) = self.control.pending.as_mut() {
            operation.result = value;
        }
    }

    /// The pending request failed after it returned (work off the UI
    /// thread): it settles with `value` (from `failure`), with its
    /// `request_id`, as if it had failed at once.
    pub(super) fn set_control_failure(&mut self, value: Value) {
        if let Some(operation) = self.control.pending.as_mut() {
            operation.failure = Some(value);
        }
    }

    /// Whether a control client, not the person at the screen, is using `id`,
    /// a control its plugin keeps for that person (API v115). The client's
    /// request then fails.
    pub(super) fn control_refuses_person_only(&mut self, id: &str) -> bool {
        if self.control.routing {
            self.set_control_failure(failure(
                "person_only",
                format!("Only the person at the screen can use {id}; ask them to do it"),
            ));
        }
        self.control.routing
    }

    pub(super) fn control_track(&mut self, task: Task<Message>) -> Task<Message> {
        let operation = self.control_track_operation(task);
        match self.control.idle_rollover.take() {
            Some(pick) => Task::batch([operation, pick]),
            None => operation,
        }
    }

    fn control_track_operation(&mut self, task: Task<Message>) -> Task<Message> {
        let track_zero_unit = self.control.pending.as_ref().is_some_and(|p| {
            p.request["op"] == "run"
                && p.request["cmd"].as_str().is_some_and(|cmd| {
                    matches!(cmd.trim().to_ascii_uppercase().as_str(), "SAVE" | "QSAVE")
                })
        });
        // Most zero-unit tasks are `Task::none()` and have already completed
        // synchronously. SAVE/QSAVE are the deliberate exception: the command
        // dispatcher returns a zero-unit Task::done(Message::Save(SaveMsg::File)), and
        // the operation must wait for that message before reporting its state.
        if task.units() == 0 && !track_zero_unit {
            return task;
        }
        let Some(p) = self.control.pending.as_mut() else {
            return task;
        };
        p.pending += 1;
        let id = p.id.clone();
        let end = id.clone();
        task.map(move |m| Message::Control(ControlMsg::Step(id.clone(), Box::new(m))))
            .chain(Task::done(Message::Control(ControlMsg::TaskDone(end))))
    }
    pub(super) fn control_step(&mut self, id: String, msg: Message) -> Task<Message> {
        if self.control.pending.as_ref().is_none_or(|p| p.id != id) {
            return Task::none();
        }
        let previous = self.active_tab;
        let target = self.control.pending.as_ref().and_then(|p| p.document_id);
        if let Some(doc) = target {
            match self.tabs.iter().position(|t| t.id == doc) {
                Some(i) => self.active_tab = i,
                // A DGN import built for a new drawing that was closed
                // meanwhile still arrives: it opens another new drawing.
                None if matches!(
                    &msg,
                    Message::ImportDialog(
                        crate::ui::window::import_dialogs::ImportDialogMsg::DgnBuilt(..)
                    )
                ) => {}
                None => {
                    self.command_line
                        .push_error(crate::t!("Automation target document closed").as_ref());
                    return Task::none();
                }
            }
        }
        self.control.routing = true;
        let task = self.update(msg);
        self.control.routing = false;
        // The step named the drawing the request goes on with
        // (`control_follow_document`): it stays the active one.
        let followed = self
            .control
            .pending
            .as_ref()
            .is_some_and(|p| p.document_id != target);
        let mut moved_to_new_tab = false;
        if let Some(pending) = self.control.pending.as_mut() {
            let op = pending.request["op"].as_str();
            // A DGN import into a new drawing opens it when its read ends:
            // the request follows that drawing, as it does when the import
            // places at once.
            let follows = (pending.document_id.is_none()
                && matches!(op, Some("new" | "open" | "activate" | "switch_document")))
                || (op == Some("dgn_import")
                    && pending.document_id == Some(pending.origin_document));
            if follows && pending.origin_document != self.tabs[self.active_tab].id {
                pending.document_id = Some(self.tabs[self.active_tab].id);
                moved_to_new_tab = op == Some("dgn_import");
            }
        }
        if target.is_some() && !moved_to_new_tab && !followed && previous < self.tabs.len() {
            self.active_tab = previous;
        }
        self.control_track(task)
    }

    /// The pending request goes on with drawing `i` (a DGN import that went
    /// into another new drawing than the one it was built for): its state
    /// and result describe that drawing, which stays the active one.
    pub(in crate::app) fn control_follow_document(&mut self, i: usize) {
        let id = self.tabs[i].id;
        if let Some(pending) = self.control.pending.as_mut() {
            pending.document_id = Some(id);
            self.active_tab = i;
        }
    }
    pub(super) fn control_task_done(&mut self, id: &str) {
        if let Some(p) = self.control.pending.as_mut().filter(|p| p.id == id) {
            p.pending = p.pending.saturating_sub(1);
        }
        self.control_settle();
    }
    /// Whether a control client drives the command running in tab `i`.
    pub(in crate::app) fn control_owns_command(&self, i: usize) -> bool {
        self.control
            .owner
            .as_ref()
            .is_some_and(|(tab, _)| self.tabs.get(i).is_some_and(|t| t.id == *tab))
    }

    pub(super) fn control_observe_user_message(&mut self, message: &Message) {
        if self.control.routing {
            return;
        }
        if matches!(
            message,
            Message::CommandLine(CommandLineMsg::Submit)
                | Message::CommandLine(CommandLineMsg::Finalize)
                | Message::CommandLine(CommandLineMsg::OptionPick(_))
                | Message::CommandLine(CommandLineMsg::Escape)
                | Message::Viewport(ViewportMsg::LeftPress)
                | Message::Viewport(ViewportMsg::LeftRelease)
                | Message::Pane(PaneMsg::Press(_))
                | Message::Pane(PaneMsg::Release(_))
                | Message::Shortcut(ShortcutMsg::Pressed(_))
                | Message::MText(MTextMsg::Ok)
                | Message::MText(MTextMsg::Cancel)
                | Message::TextInline(TextInlineMsg::Ok)
        ) {
            if let Some((i, _)) = self.open_transaction_tab() {
                self.rollback_transaction(i);
                self.command_line
                    .push_info(crate::t!("Transaction rolled back after user interaction.").as_ref());
            }
            if self.control.owner.is_some() {
                self.control.owner = None;
            }
        }
    }
    pub(super) fn control_settle(&mut self) {
        self.control_settle_inner(false);
    }

    /// `force` closes the request even while an open or a save it may have
    /// started is still running.
    fn control_settle_inner(&mut self, force: bool) {
        if self.control.pending.as_ref().is_none_or(|p| p.pending != 0) {
            return;
        }
        if !force && self.file_jobs.opening.is_some() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !force
            && (!self.file_jobs.active_save_jobs.is_empty() || self.pending.pending_native_thumbnail_save.is_some())
        {
            return;
        }
        let Some(p) = self.control.pending.take() else {
            return;
        };
        let previous = self.active_tab;
        if let Some(index) = p
            .document_id
            .and_then(|id| self.tabs.iter().position(|tab| tab.id == id))
        {
            self.active_tab = index;
        }
        let is_offscreen_capture =
            p.request["op"] == "capture" && offscreen_capture::is_offscreen_capture(&p.request);
        let failed = p.failure.is_some() || self.command_line.error_revision != p.error_revision;
        let waiting = self.tabs[self.active_tab].active_cmd.is_some()
            || self.active_modal.is_some()
            // XATTACH of an IFC file attaches nothing until its plan
            // settings are confirmed (#4839).
            || self.dialogs.import_dialogs.ifc_plan.is_some()
            || self.mtext_editor.is_some()
            || self.text_inline.is_some();
        if !is_offscreen_capture && !waiting {
            self.control.owner = None;
        }
        // A command that starts after the request returned (one that asks
        // for a file first) belongs to the client that ran it.
        if matches!(p.request["op"].as_str(), Some("run" | "start"))
            && self.control.owner.is_none()
            && self.tabs[self.active_tab].active_cmd.is_some()
        {
            let client = p.request["client_id"].as_str().unwrap_or("default").to_owned();
            self.control.owner = Some((self.tabs[self.active_tab].id, client));
        }
        let status = if failed {
            "failed"
        } else if p.cancelled || p.request["op"] == "cancel" {
            "cancelled"
        } else if waiting && !is_offscreen_capture {
            "waiting_input"
        } else {
            "completed"
        };
        // A step that restored a whole document snapshot bumps geometry as a
        // whole, and the journal answers `None` for anything spanning it. The
        // step's own delta named what it added and removed, so report that
        // rather than claiming nothing can be said.
        let changes = match self.tabs[self.active_tab]
            .scene
            .changes_since(p.document_epoch)
        {
            Some(values) => Some(values),
            None => self
                .control
                .take_history_changes()
                .or_else(|| self.undo_entity_changes_since(p.undo_depth)),
        }
        .map(|values| {
            values
                .into_iter()
                .take(1000)
                .map(|(handle, kind)| {
                    json!({"handle":format!("{:X}",handle.value()),"kind":format!("{kind:?}")})
                })
                .collect::<Vec<_>>()
        });
        let response = match p.failure.clone() {
            Some(mut reply) => {
                reply["request_id"] = json!(p.id);
                reply
            }
            None => {
                json!({"ok":!failed,"status":status,"request_id":p.id,"error":if failed{self.command_line.last_error.clone()}else{None},"result":p.result,"changes":changes,"state":self.control_state()})
            }
        };
        self.control.serial += 1;
        self.control.events.push_back(json!({"sequence":self.control.serial,"request_id":p.id,"status":status,"document_id":self.tabs[self.active_tab].id,"revision":self.tabs[self.active_tab].edit_revision}));
        while self.control.events.len() > 128 {
            self.control.events.pop_front();
        }
        self.control
            .completed
            .push_back((p.id, p.request, response));
        while self.control.completed.len() > 128 {
            self.control.completed.pop_front();
        }
        if previous < self.tabs.len() {
            self.active_tab = previous;
        }
        crate::ui::ribbon::keytip_note_command_finished();
    }
}
mod actions;
mod ui_actions;
mod cui;
pub(crate) mod vision;
pub(crate) use actions::{color_value, property_json, row_id};
mod dgn_import;
mod entities;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod http_bridge;
mod interactive;
mod node_graph;
mod offscreen_capture;
pub(in crate::app) use offscreen_capture::{
    shade_plot_dpi, shaded_viewport_rasters, ShadedViewportPlot,
};
#[cfg(test)]
pub(in crate::app) use offscreen_capture::paint_raster_edges;
#[cfg(not(target_arch = "wasm32"))]
mod offscreen_gpu;
#[cfg(test)]
pub(in crate::app) use offscreen_gpu::{gpu_available, gpu_reads_mesh_depth};
mod plot_points;
pub(in crate::app) use plot_points::{lay_points, plots_points, viewports_in_plot, ViewInPlot};
mod plugins;
pub(in crate::app) mod sheets;
pub(crate) mod xrefs;
pub(crate) use sheets::new_guid_v4;
pub(crate) use sheets::{layout_listing, page_setup_read};
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::PaneMsg;
use crate::ui::messages::ControlMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::TextInlineMsg;
use crate::ui::messages::HistoryMsg;
pub(crate) mod block_ops;
pub(crate) mod spellcheck;
pub(crate) mod text_ops;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod action_table_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod cut_picture_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod embed_image_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod face_hiding_tests;
#[cfg(test)]
mod p1_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod save_tests;
pub(super) fn controlled_open_pending(app: &OpenCADStudio) -> bool {
    app.control
        .pending
        .as_ref()
        .is_some_and(|pending| pending.request["op"] == "open")
}

#[cfg(test)]
mod tests;
