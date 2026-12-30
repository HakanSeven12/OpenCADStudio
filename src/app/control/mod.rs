//! Semantic control shared by the GUI, headless client and web adapter.
use super::{Message, OpenCADStudio};
use crate::command::{InputKind, StepInput};
use iced::Task;
use serde_json::{json, Value};
use std::{collections::VecDeque, sync::OnceLock};
pub use crate::ui::messages::{Envelope, Reply};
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
    let mut queue = WEB_RESULTS.lock().unwrap();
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
    let mut queue = WEB_QUEUE.lock().unwrap();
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
    let mut queue = WEB_RESULTS.lock().unwrap();
    let position = queue.iter().position(|(candidate, _)| candidate == id)?;
    Some(queue.remove(position).unwrap().1.to_string())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn web_request() -> Option<Envelope> {
    let (id, request) = WEB_QUEUE.lock().unwrap().pop_front()?;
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

fn command_examples(name: &str) -> &'static [&'static str] {
    match name {
        "LINE" => &["LINE 0,0 10,10"],
        "CIRCLE" => &["CIRCLE 5,5 3"],
        "PLINE" => &["PLINE 0,0 10,0 10,10 C"],
        "ZOOM" => &["ZOOM EXTENTS"],
        "MOVE" => &["MOVE 0,0 100,0"],
        "ROTATE" => &["ROTATE 0,0 90"],
        "UCS" => &["UCS Z 90"],
        "PDMODE" => &["PDMODE 3"],
        "LTSCALE" => &["LTSCALE 2.5"],
        _ => &[],
    }
}

fn command_category(name: &str) -> &'static str {
    if [
        "LINE", "CIRCLE", "PLINE", "ARC", "ELLIPSE", "POINT", "SPLINE", "RECT", "RECTANG",
        "POLYGON", "HATCH", "RAY", "XLINE", "3DPOLY", "MLINE", "TEXT", "MTEXT", "TABLE",
    ]
    .contains(&name)
    {
        "create"
    } else if [
        "MOVE",
        "COPY",
        "ROTATE",
        "SCALE",
        "MIRROR",
        "ERASE",
        "TRIM",
        "EXTEND",
        "OFFSET",
        "FILLET",
        "CHAMFER",
        "BREAK",
        "JOIN",
        "EXPLODE",
        "TXTEXP",
        "STRETCH",
        "ARRAY",
        "PEDIT",
        "SPLINEDIT",
        "REVERSE",
        "ALIGN",
        "ADDVERTEX",
        "DELVERTEX",
    ]
    .contains(&name)
    {
        "modify"
    } else if [
        "DIST",
        "ID",
        "AREA",
        "MEASURE",
        "MEASUREGEOM",
        "MEASURERADIUS",
        "MEASUREANGLE",
    ]
    .contains(&name)
    {
        "inspect"
    } else if ["ZOOM", "PAN", "UCS", "PLAN", "VPORTS", "3DORBIT"].contains(&name) {
        "view"
    } else if name.starts_with("DIM") || ["LEADER", "MLEADER", "TOLERANCE"].contains(&name) {
        "annotate"
    } else if [
        "GEOMCONSTRAINT",
        "GCCOINCIDENT",
        "GCCOLLINEAR",
        "GCPARALLEL",
        "GCPERPENDICULAR",
        "GCTANGENT",
        "GCSYMMETRIC",
        "QCONSTRAINT",
        "PCONSTRAINT",
        "GCHORIZONTAL",
        "VCONSTRAINT",
        "ECONSTRAINT",
        "GCEQUAL",
        "TCONSTRAINT",
        "GCCONCENTRIC",
        "NRCONSTRAINT",
        "LCONSTRAINT",
        "DELCONSTRAINT",
    ]
    .contains(&name)
    {
        "parametric"
    } else if [
        "BOX",
        "CYLINDER",
        "CONE",
        "SPHERE",
        "TORUS",
        "WEDGE",
        "EXTRUDE",
        "REVOLVE",
        "SWEEP",
        "LOFT",
        "UNION",
        "SUBTRACT",
        "INTERSECT",
        "PRESSPULL",
    ]
    .contains(&name)
    {
        "model"
    } else {
        "other"
    }
}

fn command_selection_policy(name: &str) -> &'static str {
    if [
        "ARRAY",
        "ARRAYPATH",
        "ARRAYPOLAR",
        "ARRAYRECT",
        "BLOCK",
        "COPY",
        "COPYCLIP",
        "CUTCLIP",
        "DCDISPLAY",
        "DIMDISASSOCIATE",
        "DIMREASSOCIATE",
        "ERASE",
        "EXPLODE",
        "TXTEXP",
        "TXT2MTXT",
        "GROUP",
        "LAYFRZ",
        "LAYLCK",
        "LAYCUR",
        "LAYMCUR",
        "LAYOFF",
        "LAYULK",
        "MIRROR",
        "MOVE",
        "ROTATE",
        "SCALE",
        "STRETCH",
    ]
    .contains(&name)
    {
        "current_selection_or_prompt"
    } else {
        "command_defined"
    }
}

pub(super) fn active_command_metadata(command: &dyn crate::command::CadCommand) -> Value {
    let options = command.options();
    let mut accepts = Vec::new();
    if command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()) {
        accepts.push("selection");
    }
    if command.object_point_pick().is_some_and(|c| c.needs_structure_point_pick()) {
        accepts.push("structure");
    }
    if command.needs_entity_pick() {
        accepts.push("entity");
    }
    if accepts.is_empty() && !command.tangent_input().is_some_and(|c| c.needs_tangent_pick()) {
        let kind = match command.input_kind() {
            InputKind::Point => "point",
            InputKind::SingleToken => "token",
            InputKind::FreeText => "text",
        };
        // A point step that also takes keyword letters (MOVE/COPY's base
        // point with [Displacement]) reports SingleToken so the letters reach
        // the command line, but it still takes a point.
        if command.point_step_accepts_keywords() && kind != "point" {
            accepts.push("point");
        }
        accepts.push(kind);
        if command.point_step_accepts_keywords() && !accepts.contains(&"token") {
            accepts.push("token");
        }
    }
    if options.iter().any(|option| !option.keyword.is_empty()) && !accepts.contains(&"token") {
        accepts.push("token");
    }
    accepts.push("enter");

    let input_example = if accepts.contains(&"point") {
        json!({"op":"input","kind":"point","point":[0,0,0],"space":"wcs"})
    } else if accepts.contains(&"entity") {
        json!({"op":"input","kind":"entity","handle":"HANDLE","point":[0,0,0]})
    } else if accepts.contains(&"structure") {
        json!({"op":"input","kind":"structure","handle":"HANDLE","point":[0,0,0]})
    } else if accepts.contains(&"selection") {
        json!({"op":"input","kind":"selection"})
    } else if accepts.contains(&"text") {
        json!({"op":"input","kind":"text","text":"value"})
    } else if accepts.contains(&"token") {
        let token = options
            .iter()
            .find(|option| !option.keyword.is_empty())
            .map_or("VALUE", |option| option.keyword.as_str());
        json!({"op":"input","kind":"token","text":token})
    } else {
        json!({"op":"input","kind":"enter"})
    };

    json!({
        "name":command.reported_name(),
        "prompt":command.prompt(),
        "accepts":accepts,
        "input_example":input_example,
        "options":options.iter().map(|option| json!({
            "label":option.label,
            "keyword":option.keyword,
            "kind":if option.keyword.is_empty(){"enter"}else{"token"}
        })).collect::<Vec<_>>(),
        "entity_pick":command.needs_entity_pick(),
        "structure_pick":command.object_point_pick().is_some_and(|c| c.needs_structure_point_pick()),
        "selection":command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()),
        "tangent_pick":command.tangent_input().is_some_and(|c| c.needs_tangent_pick()),
        "free_text":command.is_free_text_step()
    })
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
        let op = req["op"].as_str().unwrap_or("");
        self.expire_open_transaction();
        let query = matches!(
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
        );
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
        if req["protocol"].as_u64().is_some_and(|v| v != 1) {
            return (
                failure("protocol_mismatch", "Protocol 1 required"),
                Task::none(),
            );
        }
        if req["session_id"]
            .as_str()
            .is_some_and(|v| v != session_id())
        {
            return (
                failure(
                    "session_changed",
                    "Reconnect; do not replay mutations in a new session",
                ),
                Task::none(),
            );
        }
        if op == "hello" || op == "state" {
            return (self.control_state(), Task::none());
        }
        if op == "operation" {
            let id = req["request_id"].as_str().unwrap_or("");
            let response = if let Some(p) = self.control.pending.as_ref().filter(|p| p.id == id) {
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
            };
            return (response, Task::none());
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
                    return (
                        failure(
                            "unknown_command",
                            format!(
                                "Unknown command {requested}; call commands without name to list commands"
                            ),
                        ),
                        Task::none(),
                    );
                };
                return (
                    json!({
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
                    }),
                    Task::none(),
                );
            }
            if let Some(search) = req["search"].as_str().filter(|search| !search.is_empty()) {
                let search = search.to_ascii_uppercase();
                names.retain(|name| name.contains(&search));
            }
            let count = names.len();
            let offset = req["offset"].as_u64().unwrap_or(0) as usize;
            let limit = req["limit"].as_u64().unwrap_or(200).min(1000) as usize;
            let commands: Vec<String> = names.into_iter().skip(offset).take(limit).collect();
            return (
                json!({
                    "ok":true,"count":count,"returned":commands.len(),
                    "next_offset":(offset + commands.len() < count).then_some(offset + commands.len()),
                    "commands":commands,"actions":actions::NAMES,
                    "detail_parameters":{"name":"LINE"},"search_parameter":{"search":"LINE"},
                    "guidance":"Request one command by name for batch examples and interactive input guidance."
                }),
                Task::none(),
            );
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
            let id = match string(&req, "request_id") {
                Ok(v) if v.len() <= 128 => v.to_owned(),
                _ => {
                    return (
                        failure(
                            "request_id_required",
                            "Supply a unique request_id (maximum 128 bytes)",
                        ),
                        Task::none(),
                    );
                }
            };
            if let Some((_, old, result)) = self.control.completed.iter().find(|(i, _, _)| i == &id)
            {
                return (
                    if old == &req {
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
                );
            }
            if let Some(p) = &self.control.pending {
                // `cancel` is a reference to the pending request, not a
                // replay of its payload. It must reach the interactive cancel
                // branch below even when it uses the same request_id.
                if p.id == id && op != "cancel" {
                    return (
                        if p.request == req {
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
                    );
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
                    return (
                        response
                            .unwrap_or_else(|| failure("busy", "Wait for the running operation")),
                        Task::none(),
                    );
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
                    return (
                        response
                            .unwrap_or_else(|| failure("busy", "Wait for the running operation")),
                        task,
                    );
                }
                return (
                    failure("busy", "Wait for the running operation"),
                    Task::none(),
                );
            }
            id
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
            let response = match op {
                "properties" => self.control_properties(),
                "measure" => self.control_measure(&req),
                "takeoff" => self.control_takeoff(&req),
                "check_clearances" => self.control_check_clearances(&req),
                "measure_text" => self.control_measure_text(&req),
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
                "xdata_get" => self.xdata_read(&req),
                "get_selection" => self.control_get_selection(),
                "text_search" => self.control_text_search(&req).unwrap_or_else(|e| e),
                "text_audit" => self.control_text_audit(&req).unwrap_or_else(|e| e),
                "blocks" | "block_instances" | "cad_get_blocks" | "cad_extract_block_instances" => {
                    self.control_blocks(&req).unwrap_or_else(|e| e)
                }
                "history" => {
                    json!({"ok":true,"entries":self.command_line.history.iter().map(|e|json!({"kind":format!("{:?}",e.kind),"text":e.text})).collect::<Vec<_>>()})
                }
                "checkpoint_list" => self.control_checkpoint_list(),
                _ => self.automation_op_inner(&req.to_string()),
            };
            return (response, Task::none());
        }
        let client = req["client_id"].as_str().unwrap_or("default").to_owned();
        if let Some(refusal) =
            self.transaction_request_refusal(op, query, &client, &req)
        {
            return (refusal, Task::none());
        }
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
                .is_some_and(|(owner_tab, owner)| *owner_tab == tab.id && *owner != client);
        let offscreen_capture_req =
            op == "capture" && offscreen_capture::is_offscreen_capture(&req);
        if tab.active_cmd.is_some()
            && !offscreen_capture_req
            && (cancels_foreign_command
                || (self.control.owner.as_ref() != Some(&(tab.id, client.clone()))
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
            return (busy, Task::none());
        }
        if (matches!(op, "run" | "script_run" | "command" | "start" | "input")
            || offscreen_capture_req)
            && tab.is_start
        {
            return (
                failure("no_document", "Create or open a drawing first"),
                Task::none(),
            );
        }
        if let Some(expected) = req["selection"].as_array() {
            let actual: Vec<Value> = tab
                .scene
                .selected_handles_in_order()
                .iter()
                .map(|h| json!(format!("{:X}", h.value())))
                .collect();
            if &actual != expected {
                return (
                    failure(
                        "selection_changed",
                        "Read state and confirm the current selection",
                    ),
                    Task::none(),
                );
            }
        }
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
        let action = self.control_action(&req);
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

    /// Serve a read or semantic edit addressed to an open document that is
    /// not the visible tab (#2032): the request runs against that document's
    /// live scene (its undo history, revision and dirty state), and the
    /// visible tab, its command, selection and camera stay as they were. The
    /// document is only made current for the duration of this call, so the
    /// GUI never draws it.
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
            "new" => {
                if let Some(template) = req["template"].as_str() {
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
                }
            }
            "open" if req.get("data_base64").is_some() => {
                let (name, bytes) = open_bytes_request(req)?;
                #[cfg(target_arch = "wasm32")]
                {
                    if self.file_jobs.opening.is_some() {
                        return Err(failure("busy", "Another drawing is still opening"));
                    }
                    self.open_web_bytes(name, bytes)
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let _ = (name, bytes);
                    return Err(failure(
                        "invalid_request",
                        "data_base64 is for the web build; supply path",
                    ));
                }
            }
            "open" => self.update(Message::FileOpen(FileOpenMsg::OpenExternal(std::path::PathBuf::from(string(
                req, "path",
            )?)))),
            "font_register" => {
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
                Task::none()
            }
            "activate" | "switch_document" => {
                let i = self
                    .tabs
                    .iter()
                    .position(|t| Some(t.id) == req["document_id"].as_u64())
                    .ok_or_else(|| failure("document_closed", "Document absent"))?;
                self.update(Message::Tab(TabMsg::Switch(i)))
            }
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
            "input" => {
                if self.tabs[i].active_cmd.is_none() {
                    return Err(failure("no_command", "No command waiting for input"));
                }
                match string(req, "kind")? {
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
                }
            }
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
            "select" => {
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
                Task::none()
            }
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
            "plugin_panel_action" => {
                let result = self.automation_op_inner(&req.to_string());
                if result["ok"] != true {
                    return Err(result);
                }
                self.set_control_result(result);
                Task::none()
            }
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
            "save" => {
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
                if self.windows.main_window.is_none() {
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
                        path,
                        version,
                        if require_new_destination {
                            super::SavePurpose::SaveAsNew
                        } else {
                            super::SavePurpose::SaveAs
                        },
                        super::SaveContinuation::None,
                        true,
                        true,
                    )
                }
            }
            // Web: no filesystem path; the drawing comes back in the reply.
            #[cfg(target_arch = "wasm32")]
            "save" => {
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
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            "save_verified" => {
                if let Some(refusal) = self.read_only_save_refusal() {
                    return Err(refusal);
                }
                let result = self.save_verified_request(req)?;
                self.set_control_result(result);
                Task::none()
            }
            "capture" => {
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
                Task::none()
            }
            "stop" => {
                self.control.enabled = false;
                Task::none()
            }
            _ => return Err(failure("unknown_operation", "Unknown operation")),
        })
    }

    fn expire_open_transaction(&mut self) {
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

    fn transaction_request_refusal(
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

    fn control_tx_begin(&mut self, req: &Value) -> Result<(), Value> {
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

    fn control_tx_commit(&mut self, req: &Value) -> Result<(), Value> {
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

    fn control_tx_rollback(&mut self, req: &Value) -> Result<(), Value> {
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

    fn control_checkpoint_list(&self) -> Value {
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

    fn control_checkpoint_save(&mut self, req: &Value) -> Result<(), Value> {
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

    fn control_checkpoint_restore(&mut self, req: &Value) -> Result<(), Value> {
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

    fn control_checkpoint_discard(&mut self, req: &Value) -> Result<(), Value> {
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
        let p = self.control.pending.take().unwrap();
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
    pub(super) fn control_measure(&self, req: &Value) -> Value {
        let tab = &self.tabs[self.active_tab];
        let requested: Vec<document::Handle> = req["handles"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .filter_map(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                    .map(document::Handle::new)
                    .collect()
            })
            .unwrap_or_else(|| tab.scene.selected_handles_in_order());
        let mut out = Vec::new();
        for handle in requested {
            let Some(entity) = tab.scene.session.document.get_entity(handle) else {
                continue;
            };
            let metrics = tab
                .scene
                .models.meshes
                .get(&handle)
                .or_else(|| tab.scene.models.block_meshes.get(&handle))
                .cloned()
                .or_else(|| {
                    let h = &tab.scene.session.document.header;
                    crate::scene::convert::solid3d_tess::tessellate_volume(
                        entity,
                        [1.; 4],
                        h.facet_resolution,
                        crate::entities::solid3d::display_deflection(h, h.facet_resolution),
                        crate::entities::solid3d::clamp_header_isolines(h.isolines),
                        tab.scene.display_settings.edge_smooth,
                    )
                });
            let valid_bounds = |(min, max): &([f64; 3], [f64; 3])| {
                (0..3).all(|axis| {
                    min[axis].is_finite() && max[axis].is_finite() && min[axis] <= max[axis]
                })
            };
            let solid_bounds = if let document::EntityType::Solid3D(solid) = entity {
                crate::scene::convert::solid3d_tess::solid_record(solid)
                    .and_then(|body| ocs_solid::model::aabb(&body))
                    .map(|bounds| (bounds.min, bounds.max))
                    .filter(valid_bounds)
                    .or_else(|| {
                        let mesh = metrics
                            .as_ref()?
                            .lods
                            .iter()
                            .find(|mesh| !mesh.verts.is_empty())?;
                        let mut min = [f64::INFINITY; 3];
                        let mut max = [f64::NEG_INFINITY; 3];
                        // Reconstruct world coordinates; the f32 culling box loses
                        // small dimensions at large drawing offsets.
                        for (index, high) in mesh.verts.iter().enumerate() {
                            let low = mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]);
                            let point = std::array::from_fn::<_, 3, _>(|axis| {
                                high[axis] as f64 + low[axis] as f64
                            });
                            if point.iter().all(|value| value.is_finite()) {
                                for axis in 0..3 {
                                    min[axis] = min[axis].min(point[axis]);
                                    max[axis] = max[axis].max(point[axis]);
                                }
                            }
                        }
                        Some((min, max)).filter(valid_bounds)
                    })
            } else {
                None
            };
            let (min, max) = solid_bounds.unwrap_or_else(|| {
                crate::scene::convert::tess::entity_bounds_in(&tab.scene.session.document, entity)
            });
            let curve = crate::entities::curve::entity_curve(entity).map(|planar| {
                let length = planar.curve.length();
                json!({
                    "bounded":length.is_finite(),
                    "closed":planar.curve.is_closed(),
                    "length":length.is_finite().then_some(length),
                    "area":planar.curve.is_closed().then(|| planar.curve.chord_closed_area().unwrap_or(0.0).abs())
                })
            }).or_else(|| {
                // A curve on no plane has a length, but encloses no area (#6402).
                let curve = crate::entities::curve::entity_spatial_measurement(entity)?;
                Some(json!({"bounded":true,"closed":curve.is_closed(),"length":curve.length(),"area":null}))
            });
            out.push(json!({"handle":format!("{:X}",handle.value()),"type":crate::entities::names::ui_name(entity),"bounds":{"min":min,"max":max},"curve":curve,"mesh":metrics.map(|m|json!({"vertices":m.metrics.vertices,"triangles":m.metrics.triangles,"surface_area":m.metrics.surface_area,"volume":m.metrics.volume,"centroid":m.metrics.centroid,"moment_of_inertia":m.metrics.moment_of_inertia,"principal_directions":m.metrics.principal_directions,"principal_moments":m.metrics.principal_moments,"product_of_inertia":m.metrics.product_of_inertia,"radii_of_gyration":m.metrics.radii_of_gyration}))}));
        }
        json!({"ok":true,"document_id":tab.id,"geometry_revision":tab.scene.epochs.geometry_epoch,"measurements":out})
    }

    pub(super) fn control_measure_text(&self, req: &Value) -> Value {
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let Some(text) = req["text"].as_str().filter(|s| !s.is_empty()) else {
            return json!({
                "ok": false,
                "code": "text_required",
                "error": "measure_text requires a non-empty 'text' string"
            });
        };
        let height = req["height"]
            .as_f64()
            .filter(|h| h.is_finite() && *h > 0.0)
            .unwrap_or(2.5);
        let style = req["style"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Standard")
            .to_string();
        let wrap_width = req["width"]
            .as_f64()
            .filter(|w| w.is_finite() && *w > 0.0);
        let as_mtext = req["multiline"].as_bool().unwrap_or(false)
            || wrap_width.is_some()
            || text.contains('\n')
            || text.contains("\\P");
        let origin = document::types::Vector3::new(0.0, 0.0, 0.0);
        let entity = if as_mtext {
            let mut mt = document::entities::MText::with_value(text, origin).with_height(height);
            mt.style = style.clone();
            if let Some(w) = wrap_width {
                mt.rectangle_width = w;
            }
            document::EntityType::MText(Box::new(mt))
        } else {
            let mut t = document::entities::Text::with_value(text, origin).with_height(height);
            t.style = style.clone();
            document::EntityType::Text(Box::new(t))
        };
        let (min3, max3) = crate::scene::convert::tess::entity_bounds_in(doc, &entity);
        let (w, h) = if min3[0].is_finite()
            && min3[1].is_finite()
            && max3[0].is_finite()
            && max3[1].is_finite()
        {
            ((max3[0] - min3[0]).max(0.0), (max3[1] - min3[1]).max(0.0))
        } else {
            (0.0, 0.0)
        };
        json!({
            "ok": true,
            "document_id": tab.id,
            "entity_type": if as_mtext { "MText" } else { "Text" },
            "style": style,
            "height_input": height,
            "width": w,
            "height": h,
            "bounds": [min3[0], min3[1], max3[0], max3[1]],
        })
    }

    pub(super) fn control_takeoff(&self, req: &Value) -> Value {
        let tab = &self.tabs[self.active_tab];
        let scene = &tab.scene;
        let doc = &scene.session.document;
        let layout_filter = match req.get("layout").and_then(Value::as_str) {
            Some(s) if s.eq_ignore_ascii_case("all") => None,
            Some(_) => match sheets::optional_layout_target(scene, req) {
                Ok(target) => target,
                Err(e) => return e,
            },
            None => Some((
                scene.session.current_layout.clone(),
                scene.current_layout_block_handle(),
            )),
        };
        let layer_pattern = req["layer"].as_str().filter(|s| !s.is_empty());
        let types_filter: Option<Vec<String>> = req["types"].as_array().map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
                .collect()
        });

        #[derive(Default)]
        struct Acc {
            count: usize,
            total_length: f64,
            total_area: f64,
        }
        let mut groups: std::collections::BTreeMap<(String, String, Option<String>), Acc> =
            std::collections::BTreeMap::new();
        let mut total_count = 0usize;
        let mut grand_length = 0.0_f64;
        let mut grand_area = 0.0_f64;

        for entity in doc.entities() {
            if let Some((_, block_handle)) = &layout_filter {
                if entity.common().owner_handle != *block_handle {
                    continue;
                }
            }
            let layer = &entity.common().layer;
            if let Some(pat) = layer_pattern {
                if !crate::io::xref_model::wildcard_match(layer, pat) {
                    continue;
                }
            }
            let type_name = crate::entities::names::ui_name(entity).to_string();
            if let Some(ref tf) = types_filter {
                if !tf
                    .iter()
                    .any(|t| crate::app::automation::entity_type_matches(entity, t))
                {
                    continue;
                }
            }
            let block_name = match entity {
                document::EntityType::Insert(ins) => Some(ins.block_name.clone()),
                _ => None,
            };

            let mut length = 0.0_f64;
            let mut area = 0.0_f64;
            if let Some(planar) = crate::entities::curve::entity_curve(entity) {
                let len = planar.curve.length();
                if len.is_finite() {
                    length = len;
                }
                if planar.curve.is_closed() {
                    let a = planar.curve.chord_closed_area().unwrap_or(0.0).abs();
                    if a.is_finite() {
                        area = a;
                    }
                }
            } else if let document::EntityType::Hatch(hatch) = entity {
                for path in &hatch.paths {
                    for edge in &path.edges {
                        if let document::entities::BoundaryEdge::Polyline(poly) = edge {
                            let n = poly.vertices.len();
                            if n >= 3 {
                                let mut s = 0.0_f64;
                                for k in 0..n {
                                    let p0 = poly.vertices[k];
                                    let p1 = poly.vertices[(k + 1) % n];
                                    s += p0.x * p1.y - p1.x * p0.y;
                                }
                                area += (s * 0.5).abs();
                            }
                        }
                    }
                }
            }

            let acc = groups
                .entry((layer.clone(), type_name, block_name))
                .or_default();
            acc.count += 1;
            acc.total_length += length;
            acc.total_area += area;
            total_count += 1;
            grand_length += length;
            grand_area += area;
        }

        let rows: Vec<Value> = groups
            .into_iter()
            .map(|((layer, entity_type, block), acc)| {
                json!({
                    "layer": layer,
                    "type": entity_type,
                    "block": block,
                    "count": acc.count,
                    "total_length": acc.total_length,
                    "total_area": acc.total_area,
                })
            })
            .collect();
        let units = crate::app::properties::insunits_name(doc.header.insertion_units);
        let layout_name = layout_filter
            .map(|(name, _)| name)
            .unwrap_or_else(|| "all".to_string());
        let totals = json!({
            "count": total_count,
            "total_length": grand_length,
            "total_area": grand_area,
        });
        let full_report = json!({
            "ok": true,
            "document_id": tab.id,
            "units": units,
            "layout": layout_name,
            "groups": rows,
            "totals": totals,
        });

        if let Some(output_path) = req["output_path"].as_str().filter(|s| !s.trim().is_empty()) {
            #[cfg(target_arch = "wasm32")]
            {
                let _ = output_path;
                return json!({
                    "ok": false,
                    "code": "unsupported_platform",
                    "error": "takeoff output_path file export is not available on wasm32"
                });
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let path = std::path::PathBuf::from(output_path.trim());
                let format = match req["format"].as_str().map(str::to_ascii_lowercase).as_deref() {
                    Some("csv") => "csv",
                    Some("json") => "json",
                    Some(other) => {
                        return json!({
                            "ok": false,
                            "code": "invalid_format",
                            "error": format!("Unsupported takeoff format '{other}'; expected 'csv' or 'json'")
                        });
                    }
                    None => {
                        if path
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
                        {
                            "csv"
                        } else {
                            "json"
                        }
                    }
                };
                let bytes: Vec<u8> = if format == "csv" {
                    let csv_escape = |s: &str| -> String {
                        if s.contains([',', '"', '\n', '\r']) {
                            format!("\"{}\"", s.replace('"', "\"\""))
                        } else {
                            s.to_string()
                        }
                    };
                    let mut out = String::from("layer,type,block,count,total_length,total_area\n");
                    if let Some(arr) = full_report["groups"].as_array() {
                        for row in arr {
                            let layer = row["layer"].as_str().unwrap_or("");
                            let kind = row["type"].as_str().unwrap_or("");
                            let block = row["block"].as_str().unwrap_or("");
                            let count = row["count"].as_u64().unwrap_or(0);
                            let length = row["total_length"].as_f64().unwrap_or(0.0);
                            let area = row["total_area"].as_f64().unwrap_or(0.0);
                            out.push_str(&format!(
                                "{},{},{},{},{:.6},{:.6}\n",
                                csv_escape(layer),
                                csv_escape(kind),
                                csv_escape(block),
                                count,
                                length,
                                area
                            ));
                        }
                    }
                    out.into_bytes()
                } else {
                    match serde_json::to_vec_pretty(&full_report) {
                        Ok(v) => v,
                        Err(e) => {
                            return json!({
                                "ok": false,
                                "code": "serialize_error",
                                "error": format!("Failed to serialize takeoff JSON: {e}")
                            });
                        }
                    }
                };
                if let Some(parent) = path.parent() {
                    if !parent.as_os_str().is_empty() {
                        if let Err(e) = std::fs::create_dir_all(parent) {
                            return json!({
                                "ok": false,
                                "code": "io_error",
                                "error": format!("Failed to create output directory: {e}")
                            });
                        }
                    }
                }
                if let Err(e) = crate::io::write_file_atomic(&path, &bytes) {
                    return json!({
                        "ok": false,
                        "code": "io_error",
                        "error": format!("Failed to write takeoff export: {e}")
                    });
                }
                let group_count = full_report["groups"]
                    .as_array()
                    .map_or(0, Vec::len);
                return json!({
                    "ok": true,
                    "document_id": tab.id,
                    "units": units,
                    "layout": layout_name,
                    "group_count": group_count,
                    "totals": totals,
                    "exported_path": path.to_string_lossy(),
                    "exported_format": format,
                    "exported_bytes": bytes.len(),
                });
            }
        }

        full_report
    }

    pub(super) fn control_check_clearances(&self, req: &Value) -> Value {
        let tab = &self.tabs[self.active_tab];
        let scene = &tab.scene;
        let doc = &scene.session.document;
        let layout_filter = match sheets::optional_layout_target(scene, req) {
            Ok(Some(target)) => target,
            Ok(None) => (
                scene.session.current_layout.clone(),
                scene.current_layout_block_handle(),
            ),
            Err(e) => return e,
        };
        let margin = req["margin"]
            .as_f64()
            .filter(|m| m.is_finite() && *m >= 0.0)
            .unwrap_or(0.0);
        let limit = req["limit"].as_u64().unwrap_or(200).min(2000) as usize;

        let explicit_handles: Option<std::collections::HashSet<u64>> =
            req["handles"].as_array().map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter_map(|s| u64::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok())
                    .collect()
            });
        let target_layers: Option<Vec<&str>> = req["target_layers"]
            .as_array()
            .map(|arr| arr.iter().filter_map(Value::as_str).collect());
        let obstacle_layers: Option<Vec<&str>> = req["obstacle_layers"]
            .as_array()
            .map(|arr| arr.iter().filter_map(Value::as_str).collect());

        struct BoxedEnt<'a> {
            handle: document::Handle,
            kind: &'static str,
            layer: &'a str,
            min: [f64; 2],
            max: [f64; 2],
        }
        let mut targets = Vec::new();
        let mut obstacles = Vec::new();
        for entity in doc.entities() {
            if entity.common().owner_handle != layout_filter.1 {
                continue;
            }
            let (min3, max3) = crate::scene::convert::tess::entity_bounds_in(doc, entity);
            if !min3[0].is_finite()
                || !min3[1].is_finite()
                || !max3[0].is_finite()
                || !max3[1].is_finite()
            {
                continue;
            }
            let h = entity.common().handle;
            let layer = entity.common().layer.as_str();
            let kind = crate::entities::names::ui_name(entity);
            let is_target = if let Some(ref hs) = explicit_handles {
                hs.contains(&h.value())
            } else if let Some(ref tl) = target_layers {
                tl.iter()
                    .any(|pat| crate::io::xref_model::wildcard_match(layer, pat))
            } else {
                matches!(
                    entity,
                    document::EntityType::Text(_)
                        | document::EntityType::MText(_)
                        | document::EntityType::MultiLeader(_)
                )
            };
            let is_obstacle = if let Some(ref ol) = obstacle_layers {
                ol.iter()
                    .any(|pat| crate::io::xref_model::wildcard_match(layer, pat))
            } else {
                true
            };
            if is_target {
                targets.push(BoxedEnt {
                    handle: h,
                    kind,
                    layer,
                    min: [min3[0], min3[1]],
                    max: [max3[0], max3[1]],
                });
            }
            if is_obstacle {
                obstacles.push(BoxedEnt {
                    handle: h,
                    kind,
                    layer,
                    min: [min3[0], min3[1]],
                    max: [max3[0], max3[1]],
                });
            }
        }

        // Clear-placement solver mode: when `near` and `size` are supplied, find
        // the closest box of size [width, height] (plus margin) disjoint from all obstacles.
        if let (Some(near_arr), Some(size_arr)) =
            (req["near"].as_array(), req["size"].as_array())
        {
            let nx = near_arr.first().and_then(Value::as_f64);
            let ny = near_arr.get(1).and_then(Value::as_f64);
            let w = size_arr.first().and_then(Value::as_f64);
            let h = size_arr.get(1).and_then(Value::as_f64);
            let (Some(nx), Some(ny), Some(w), Some(h)) = (nx, ny, w, h) else {
                return json!({
                    "ok": false,
                    "code": "invalid_request",
                    "error": "check_clearances clear-spot solver requires near: [x, y] and size: [width, height]"
                });
            };
            if !nx.is_finite() || !ny.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
                return json!({
                    "ok": false,
                    "code": "invalid_request",
                    "error": "near must be finite and size [width, height] must be positive"
                });
            }
            let half_w = w * 0.5;
            let half_h = h * 0.5;
            let search_radius = req["search_radius"]
                .as_f64()
                .filter(|r| r.is_finite() && *r > 0.0)
                .unwrap_or_else(|| 5.0 * w.max(h));
            let step = req["step"]
                .as_f64()
                .filter(|s| s.is_finite() && *s > 0.0)
                .unwrap_or_else(|| (w.min(h) * 0.5).max(1e-3));
            let is_clear = |cx: f64, cy: f64| -> bool {
                let min_x = cx - half_w - margin;
                let min_y = cy - half_h - margin;
                let max_x = cx + half_w + margin;
                let max_y = cy + half_h + margin;
                obstacles.iter().all(|o| {
                    max_x < o.min[0] || min_x > o.max[0] || max_y < o.min[1] || min_y > o.max[1]
                })
            };

            let mut found: Option<(f64, f64, f64)> = if is_clear(nx, ny) {
                Some((nx, ny, 0.0))
            } else {
                None
            };
            if found.is_none() {
                let rings = ((search_radius / step).ceil() as usize).clamp(1, 200);
                let dirs = 16usize;
                'search: for ring in 1..=rings {
                    let r = (ring as f64 * step).min(search_radius);
                    for d in 0..dirs {
                        let angle = (d as f64) * std::f64::consts::TAU / (dirs as f64);
                        let cx = nx + r * angle.cos();
                        let cy = ny + r * angle.sin();
                        if is_clear(cx, cy) {
                            found = Some((cx, cy, r));
                            break 'search;
                        }
                    }
                }
            }
            return match found {
                Some((cx, cy, dist)) => json!({
                    "ok": true,
                    "document_id": tab.id,
                    "layout": layout_filter.0,
                    "found": true,
                    "center": [cx, cy],
                    "bounds": [cx - half_w, cy - half_h, cx + half_w, cy + half_h],
                    "distance": dist,
                    "obstacle_count": obstacles.len(),
                }),
                None => json!({
                    "ok": true,
                    "document_id": tab.id,
                    "layout": layout_filter.0,
                    "found": false,
                    "center": Value::Null,
                    "bounds": Value::Null,
                    "distance": Value::Null,
                    "obstacle_count": obstacles.len(),
                }),
            };
        }

        let mut overlaps = Vec::new();
        let mut truncated = false;
        'outer: for t in &targets {
            let tmin = [t.min[0] - margin, t.min[1] - margin];
            let tmax = [t.max[0] + margin, t.max[1] + margin];
            for o in &obstacles {
                if t.handle == o.handle {
                    continue;
                }
                if tmax[0] < o.min[0]
                    || tmin[0] > o.max[0]
                    || tmax[1] < o.min[1]
                    || tmin[1] > o.max[1]
                {
                    continue;
                }
                if overlaps.len() >= limit {
                    truncated = true;
                    break 'outer;
                }
                let ox0 = tmin[0].max(o.min[0]);
                let oy0 = tmin[1].max(o.min[1]);
                let ox1 = tmax[0].min(o.max[0]);
                let oy1 = tmax[1].min(o.max[1]);
                overlaps.push(json!({
                    "target": {
                        "handle": format!("{:X}", t.handle.value()),
                        "type": t.kind,
                        "layer": t.layer,
                        "bounds": [t.min[0], t.min[1], t.max[0], t.max[1]],
                    },
                    "obstacle": {
                        "handle": format!("{:X}", o.handle.value()),
                        "type": o.kind,
                        "layer": o.layer,
                        "bounds": [o.min[0], o.min[1], o.max[0], o.max[1]],
                    },
                    "overlap_bounds": [ox0, oy0, ox1, oy1],
                }));
            }
        }

        json!({
            "ok": true,
            "document_id": tab.id,
            "layout": layout_filter.0,
            "margin": margin,
            "checked": targets.len(),
            "obstacle_count": obstacles.len(),
            "overlap_count": overlaps.len(),
            "truncated": truncated,
            "overlaps": overlaps,
        })
    }

    pub(super) fn control_screenshot(
        &mut self,
        path: String,
        screenshot: Option<iced::window::Screenshot>,
    ) {
        let waited_for_frame = self.control.capture_after_redraw;
        let result = (|| -> Result<Value, String> {
            let s = screenshot
                .ok_or("The window is minimized or has no size; restore it and capture again")?;
            let requested_scope = self
                .control
                .pending
                .as_ref()
                .and_then(|pending| pending.request["scope"].as_str())
                .unwrap_or("viewport");
            let max_dimension = self
                .control
                .pending
                .as_ref()
                .and_then(|pending| pending.request["max_dimension"].as_u64())
                .unwrap_or(1600)
                .clamp(256, 4096) as u32;
            let annotate = self
                .control
                .pending
                .as_ref()
                .and_then(|pending| pending.request["annotate"].as_bool())
                .unwrap_or(false);

            let mut image =
                image::RgbaImage::from_raw(s.size.width, s.size.height, s.rgba.to_vec())
                    .ok_or("Renderer returned malformed image data")?;
            let mut actual_scope = "window";

            let (vp_w, vp_h) = self.tabs[self.active_tab]
                .scene
                .selection
                .borrow()
                .view
                .vp_size;
            let mut vp_logical_width = if vp_w > 0.0 {
                vp_w
            } else {
                image.width() as f32 / s.scale_factor
            };
            let mut vp_logical_height = if vp_h > 0.0 {
                vp_h
            } else {
                image.height() as f32 / s.scale_factor
            };

            if requested_scope == "viewport" {
                if let Some(bounds) = crate::ui::wrap_bar::dropdown_bounds(
                    crate::app::view::VIEWPORT_CAPTURE_BOUNDS_ID,
                ) {
                    let scale = s.scale_factor;
                    let left = (bounds.x * scale).floor().clamp(0.0, image.width() as f32) as u32;
                    let top = (bounds.y * scale).floor().clamp(0.0, image.height() as f32) as u32;
                    let right = ((bounds.x + bounds.width) * scale)
                        .ceil()
                        .clamp(0.0, image.width() as f32) as u32;
                    let bottom = ((bounds.y + bounds.height) * scale)
                        .ceil()
                        .clamp(0.0, image.height() as f32) as u32;
                    if right > left && bottom > top {
                        image = image::imageops::crop_imm(
                            &image,
                            left,
                            top,
                            right - left,
                            bottom - top,
                        )
                        .to_image();
                        actual_scope = "viewport";
                        vp_logical_width = bounds.width;
                        vp_logical_height = bounds.height;
                    }
                }
            }
            let longest = image.width().max(image.height());
            if longest > max_dimension {
                let scale = max_dimension as f64 / longest as f64;
                let width = ((image.width() as f64 * scale).round() as u32).max(1);
                let height = ((image.height() as f64 * scale).round() as u32).max(1);
                image = image::imageops::resize(
                    &image,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                );
            }

            // Spatial grounding: camera, world bounds, and visible entity centroids
            let grounding = vision::compute_grounding(
                self,
                vp_logical_width,
                vp_logical_height,
                image.width(),
                image.height(),
            );

            // Optional Set-of-Marks visual overlay badges
            if annotate {
                offscreen_capture::draw_som_annotations(&mut image, &grounding.visible_entities);
            }

            // On native, save PNG directly; on web (no filesystem), hand the
            // encoded PNG to the browser as a download named after the path.
            offscreen_capture::save_capture_png(&image, &path)?;

            let doc_unit = crate::app::properties::insunits_name(
                self.tabs[self.active_tab]
                    .scene
                    .session.document
                    .header
                    .insertion_units,
            );

            let spatial_obj =
                offscreen_capture::spatial_metadata_json(doc_unit, &image, &grounding);

            Ok(json!({
                "path": path,
                "scope": actual_scope,
                "layout": self.tabs[self.active_tab].scene.session.current_layout,
                "offscreen": false,
                "width": image.width(),
                "height": image.height(),
                "scale_factor": s.scale_factor,
                "waited_for_frame": waited_for_frame,
                "document_id": self.tabs[self.active_tab].id,
                "revision": self.tabs[self.active_tab].edit_revision,
                "camera_revision": self.tabs[self.active_tab].scene.epochs.camera_generation,
                "_spatial": spatial_obj,
                "pixel_to_world_matrix": grounding.pixel_to_world_matrix,
                "world_to_pixel_matrix": grounding.world_to_pixel_matrix,
                "viewport_world_bounds": grounding.viewport_world_bounds,
                "camera": grounding.camera,
                "annotated": annotate,
                "annotations": grounding.visible_entities.clone(),
                "visible_entities": grounding.visible_entities,
            }))
        })();
        match result {
            Ok(v) => {
                if let Some(p) = self.control.pending.as_mut() {
                    p.result = v;
                }
            }
            Err(e) => self.command_line.push_error(&e),
        }
        // `capture` is parked until this result (or error) arrives, rather
        // than being settled by the task counter used for ordinary actions.
        if let Some(p) = self
            .control
            .pending
            .as_mut()
            .filter(|p| p.request["op"] == "capture")
        {
            p.pending = 0;
        }
        self.control.capture_after_redraw = false;
        self.control_settle();
    }

    /// A frame finished rendering (or the anti-hang timer expired): start the
    /// screenshot only after the capture request has been parked.
    pub(super) fn on_control_capture_frame(&mut self, redrew: bool) -> Task<Message> {
        if !self.control.capture_frame_pending {
            return Task::none();
        }
        let Some(path) = self
            .control
            .pending
            .as_ref()
            .filter(|p| p.request["op"] == "capture")
            .and_then(|p| p.request["path"].as_str())
            .map(str::to_owned)
        else {
            self.control.capture_frame_pending = false;
            return Task::none();
        };
        // Web: iced's window screenshot needs a synchronous GPU map wasm
        // cannot provide; the canvas readback (the save-thumbnail technique)
        // only sees the drawing right after a presented frame, before the
        // browser clears the WebGL buffer — so wait for a real frame.
        #[cfg(target_arch = "wasm32")]
        {
            let expired = self
                .control
                .capture_deadline
                .is_some_and(|deadline| iced::time::Instant::now() >= deadline);
            if !redrew && !expired && crate::sys::page_visible() {
                return Task::none();
            }
            self.control.capture_frame_pending = false;
            self.control.capture_deadline = None;
            self.control.capture_after_redraw = redrew;
            // No frame to read (hidden tab or nothing redrawing): report the
            // capture as failed rather than hand back a blank canvas.
            let screenshot = if redrew {
                crate::sys::capture_canvas()
            } else {
                None
            };
            Task::done(Message::Control(ControlMsg::Screenshot(path, screenshot)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.control.capture_frame_pending = false;
            self.control.capture_after_redraw = redrew;
            // `os_window` names a window of its own (by title, or by what it
            // shows, e.g. "Options" or "CommandHistory") to capture instead.
            let named = self
                .control
                .pending
                .as_ref()
                .and_then(|pending| pending.request["os_window"].as_str())
                .and_then(|name| {
                    self.windows.os_windows
                        .iter()
                        .find(|window| {
                            format!("{:?}", window.content).contains(name)
                                || self
                                    .os_window_title(window.id)
                                    .is_some_and(|title| title.contains(name))
                        })
                        .map(|window| window.id)
                });
            let Some(window) = named.or(self.windows.main_window) else {
                return Task::done(Message::Control(ControlMsg::Screenshot(path, None)));
            };
            // A minimized window reports a failed capture instead.
            crate::app::screenshot_if_drawn(window)
                .map(move |screenshot| Message::Control(ControlMsg::Screenshot(path.clone(), screenshot)))
        }
    }

    /// `script_run` — execute a multi-line CAD command script synchronously
    /// inside a single collapsed undo step and return created handles + output.
    /// A request that starts the command `cmd` names refuses an internal
    /// step, as typed input does.
    fn refuse_internal_step(&self, cmd: &str) -> Result<(), Value> {
        match self.typed_internal_step(cmd) {
            Some(name) => Err(failure(
                "unknown_command",
                format!("Unknown command: {name}"),
            )),
            None => Ok(()),
        }
    }

    /// `refuse_internal_step` for a line that starts a command only when none
    /// runs: else it answers the running command.
    fn refuse_internal_start(&self, line: &str) -> Result<(), Value> {
        if self.tabs[self.active_tab].active_cmd.is_some() {
            return Ok(());
        }
        self.refuse_internal_step(line)
    }

    fn control_script_run(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let has_lines = req.get("lines").is_some_and(|v| !v.is_null());
        let has_script = req.get("script").is_some_and(|v| !v.is_null());
        let has_file = req.get("script_file").is_some_and(|v| !v.is_null());
        let source_count = usize::from(has_lines) + usize::from(has_script) + usize::from(has_file);
        if source_count == 0 {
            return Err(failure(
                "script_required",
                "Supply one of lines, script, or script_file",
            ));
        }
        if source_count > 1 {
            return Err(failure(
                "invalid_request",
                "Supply only one of lines, script, or script_file",
            ));
        }

        let raw_lines: Vec<String> = if has_lines {
            let arr = req["lines"]
                .as_array()
                .ok_or_else(|| failure("invalid_request", "lines must be an array of strings"))?;
            let mut out = Vec::with_capacity(arr.len());
            for (idx, item) in arr.iter().enumerate() {
                let s = item.as_str().ok_or_else(|| {
                    failure("invalid_request", format!("lines[{idx}] must be a string"))
                })?;
                out.push(s.to_string());
            }
            out
        } else if has_script {
            let text = req["script"]
                .as_str()
                .ok_or_else(|| failure("invalid_request", "script must be a string"))?;
            text.lines().map(ToString::to_string).collect()
        } else {
            let path = req["script_file"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    failure("invalid_request", "script_file must be a non-empty string")
                })?;
            #[cfg(target_arch = "wasm32")]
            {
                let _ = path;
                return Err(failure(
                    "unsupported",
                    "script_file is not supported on wasm32",
                ));
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let text = std::fs::read_to_string(path).map_err(|e| {
                    failure(
                        "read_failed",
                        format!("Could not read script_file '{path}': {e}"),
                    )
                })?;
                text.lines().map(ToString::to_string).collect()
            }
        };

        let lines: Vec<String> = raw_lines
            .into_iter()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && !l.starts_with(';'))
            .collect();
        if lines.is_empty() {
            return Err(failure(
                "script_empty",
                "Script contains no executable command lines",
            ));
        }
        for line in &lines {
            self.refuse_internal_step(line)?;
        }

        let stop_on_error = req["stop_on_error"].as_bool().unwrap_or(true);
        let i = self.active_tab;
        let before_handles: rustc_hash::FxHashSet<u64> = self.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle.value())
            .collect();
        let before_rev = self.tabs[i].edit_revision;
        let undo_before = self.tabs[i].history.undo_stack.len();
        self.push_undo_snapshot(i, "MCP SCRIPT_RUN");

        let mut executed_lines = 0usize;
        let mut output: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            let err_rev_before = self.command_line.error_revision;
            let hist_before = self.command_line.history.len();

            let task = self.run_command_line_streaming(line, true);
            let _ = self.drive_headless_task(task);
            executed_lines += 1;

            if self.command_line.history.len() > hist_before {
                for entry in &self.command_line.history[hist_before..] {
                    if !matches!(
                        entry.kind,
                        crate::ui::command_line::EntryKind::Command
                    ) {
                        output.push(entry.text.clone());
                    }
                }
            }

            if self.command_line.error_revision != err_rev_before {
                let err_msg = self
                    .command_line
                    .last_error
                    .clone()
                    .unwrap_or_else(|| format!("Command error on line {}: {line}", idx + 1));
                errors.push(err_msg);
                if stop_on_error {
                    break;
                }
            }
        }

        if self.tabs[i].active_cmd.is_some() && (!errors.is_empty() && stop_on_error) {
            let cancel_task = self.control_cancel();
            let _ = self.drive_headless_task(cancel_task);
        }

        // One UNDO reverses the entire script.
        let mut mutated = self.tabs[i].edit_revision != before_rev
            || self.tabs[i].history.undo_stack.len() > undo_before + 1;
        let after_handles: rustc_hash::FxHashSet<u64> = self.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle.value())
            .collect();
        if after_handles != before_handles {
            mutated = true;
        }
        self.finish_pending_history(i);
        if mutated {
            // Every entry the request made is one undo step. Dropping all
            // but the first lost the command's own change (#5328).
            self.tabs[i].history.join_entries_from(undo_before);
        } else if self.tabs[i].history.undo_stack.len() == undo_before + 1 {
            self.discard_last_undo_entry(i);
        }

        let mut created_raw: Vec<u64> = after_handles
            .iter()
            .copied()
            .filter(|h| !before_handles.contains(h))
            .collect();
        created_raw.sort_unstable();
        let handles: Vec<String> = created_raw.iter().map(|h| format!("{h:X}")).collect();
        let deleted = before_handles.difference(&after_handles).count();
        self.refresh_properties();

        if !errors.is_empty() && stop_on_error {
            let mut err = failure("script_error", errors[0].clone());
            err["executed_lines"] = json!(executed_lines);
            err["handles"] = json!(handles);
            err["created"] = json!(handles.len());
            err["deleted"] = json!(deleted);
            err["output"] = json!(output);
            err["errors"] = json!(errors);
            return Err(err);
        }

        self.set_control_result(json!({
            "executed_lines": executed_lines,
            "handles": handles,
            "created": handles.len(),
            "deleted": deleted,
            "output": output,
            "errors": errors,
        }));
        Ok(Task::none())
    }

    /// `command` — invoke any registered CAD command declaratively with
    /// optional preselected handles and typed arguments (points, numbers,
    /// tokens, or structured pick objects) in a single collapsed undo step.
    fn control_command(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let name = string(req, "name")?.trim();
        if name.is_empty() {
            return Err(failure("invalid_request", "name must be a non-empty string"));
        }
        let finish = req["finish"].as_bool().unwrap_or(true);
        let i = self.active_tab;

        let preselected: Option<Vec<document::Handle>> = match req.get("handles") {
            Some(v) if !v.is_null() => {
                let list = v
                    .as_array()
                    .filter(|a| !a.is_empty())
                    .ok_or_else(|| failure("invalid_request", "handles must be a non-empty array"))?;
                let mut handles = Vec::with_capacity(list.len());
                for item in list {
                    let h = u64::from_str_radix(
                        item.as_str().unwrap_or("").trim_start_matches("0x"),
                        16,
                    )
                    .map(document::Handle::new)
                    .map_err(|_| failure("invalid_handle", "Expected hexadecimal handle"))?;
                    if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                        return Err(failure(
                            "entity_absent",
                            format!("Entity {} does not exist", item),
                        ));
                    }
                    handles.push(h);
                }
                Some(handles)
            }
            _ => None,
        };

        let args: &[Value] = match req.get("args") {
            Some(v) if !v.is_null() => v
                .as_array()
                .ok_or_else(|| failure("invalid_request", "args must be an array"))?
                .as_slice(),
            _ => &[],
        };

        let before_handles: rustc_hash::FxHashSet<u64> = self.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle.value())
            .collect();
        let before_rev = self.tabs[i].edit_revision;
        let undo_before = self.tabs[i].history.undo_stack.len();
        self.push_undo_snapshot(i, &format!("MCP COMMAND {}", name.to_uppercase()));

        if let Some(ref hs) = preselected {
            let hex: Vec<String> = hs.iter().map(|h| format!("{:X}", h.value())).collect();
            let sel_res = self.automation_op_inner(&json!({"op":"select","handles":hex}).to_string());
            if sel_res["ok"] != true {
                self.discard_last_undo_entry(i);
                return Err(sel_res);
            }
        }

        let err_rev_before = self.command_line.error_revision;
        let hist_before = self.command_line.history.len();

        let start_task = self.dispatch_command(name);
        let _ = self.drive_headless_task(start_task);

        // If the caller provided preselected handles and the command still
        // opened in selection-gathering mode, hand it those handles right away.
        if let Some(ref hs) = preselected {
            if self.tabs[i]
                .active_cmd
                .as_deref()
                .is_some_and(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
            {
                let t = self.feed_command(StepInput::SelectionComplete(hs.clone()));
                let _ = self.drive_headless_task(t);
                // The set given is the whole one: Enter ends it.
                if self.tabs[i]
                    .active_cmd
                    .as_deref()
                    .and_then(|c| c.selection_gathering())
                    .is_some_and(|cap| cap.is_selection_gathering() && cap.gathers_until_enter())
                {
                    let t = self.feed_command(StepInput::Enter);
                    let _ = self.drive_headless_task(t);
                }
            }
        }

        let mut arg_error: Option<Value> = None;
        for (idx, arg) in args.iter().enumerate() {
            if self.tabs[i].active_cmd.is_none() {
                break;
            }
            let step_task = match arg {
                Value::Array(coords) if coords.len() == 2 || coords.len() == 3 => {
                    let x = coords[0].as_f64().filter(|v| v.is_finite());
                    let y = coords[1].as_f64().filter(|v| v.is_finite());
                    let z = if coords.len() == 3 {
                        coords[2].as_f64().filter(|v| v.is_finite())
                    } else {
                        Some(0.0)
                    };
                    match (x, y, z) {
                        (Some(x), Some(y), Some(z)) => {
                            self.feed_command(StepInput::Point(glam::DVec3::new(x, y, z)))
                        }
                        _ => {
                            arg_error = Some(failure(
                                "invalid_arg",
                                format!("args[{idx}]: point coordinates must be finite numbers"),
                            ));
                            break;
                        }
                    }
                }
                Value::Number(n) => self.feed_active_cmd(&n.to_string()),
                Value::String(s) => {
                    if s.is_empty() {
                        self.feed_command(StepInput::Enter)
                    } else {
                        self.feed_active_cmd(s)
                    }
                }
                Value::Object(_) => {
                    let kind = arg["kind"].as_str().unwrap_or("");
                    match kind {
                        "text" => self
                            .feed_command(StepInput::Text(arg["text"].as_str().unwrap_or("").into())),
                        "token" => match arg["text"].as_str() {
                            Some(t) => self.feed_active_cmd(t),
                            None => {
                                arg_error = Some(failure(
                                    "invalid_arg",
                                    format!("args[{idx}]: token input requires text"),
                                ));
                                break;
                            }
                        },
                        "point" => match point(arg) {
                            Ok(mut p) => {
                                match arg["space"].as_str().unwrap_or("wcs") {
                                    "wcs" => {}
                                    "ucs" => {
                                        if let Some(u) = &self.tabs[i].active_ucs {
                                            p = super::helpers::ucs_to_wcs(p, u);
                                        }
                                    }
                                    "relative" => {
                                        if let Some(base) = self.point_input.last_point {
                                            if let Some(u) = &self.tabs[i].active_ucs {
                                                p = super::helpers::ucs_rotate_vec(p, u);
                                            }
                                            p += base;
                                        } else {
                                            arg_error = Some(failure(
                                                "no_base_point",
                                                format!("args[{idx}]: relative input needs a previous point"),
                                            ));
                                            break;
                                        }
                                    }
                                    _ => {
                                        arg_error = Some(failure(
                                            "invalid_space",
                                            format!("args[{idx}]: use wcs, ucs or relative"),
                                        ));
                                        break;
                                    }
                                }
                                self.feed_command(StepInput::Point(p))
                            }
                            Err(e) => {
                                arg_error = Some(e);
                                break;
                            }
                        },
                        "entity" | "structure" => match (handle(arg), point(arg)) {
                            (Ok(h), Ok(p)) => {
                                if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                                    arg_error = Some(failure("entity_absent", "Unknown entity"));
                                    break;
                                }
                                if kind == "structure" {
                                    self.feed_command(StepInput::StructurePick(h, p))
                                } else {
                                    self.feed_picked_object(h, p)
                                }
                            }
                            (Err(e), _) | (_, Err(e)) => {
                                arg_error = Some(e);
                                break;
                            }
                        },
                        "selection" => {
                            let sel_handles = match arg["handles"].as_array() {
                                Some(list) => {
                                    let mut parsed = Vec::with_capacity(list.len());
                                    let mut bad = None;
                                    for v in list {
                                        match u64::from_str_radix(
                                            v.as_str().unwrap_or("").trim_start_matches("0x"),
                                            16,
                                        ) {
                                            Ok(raw) => {
                                                let h = document::Handle::new(raw);
                                                if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                                                    bad = Some(failure("entity_absent", format!("Entity {v} does not exist")));
                                                    break;
                                                }
                                                parsed.push(h);
                                            }
                                            Err(_) => {
                                                bad = Some(failure("invalid_handle", "Expected hexadecimal handle"));
                                                break;
                                            }
                                        }
                                    }
                                    if let Some(e) = bad {
                                        arg_error = Some(e);
                                        break;
                                    }
                                    parsed
                                }
                                None => self.tabs[i].scene.selected_handles_in_order(),
                            };
                            self.feed_command(StepInput::SelectionComplete(sel_handles))
                        }
                        "enter" => self.feed_command(StepInput::Enter),
                        _ => {
                            arg_error = Some(failure(
                                "invalid_arg",
                                format!("args[{idx}]: unknown structured input kind '{kind}'"),
                            ));
                            break;
                        }
                    }
                }
                _ => {
                    arg_error = Some(failure(
                        "invalid_arg",
                        format!("args[{idx}]: expected string, number, [x,y] point, or input object"),
                    ));
                    break;
                }
            };
            let _ = self.drive_headless_task(step_task);
        }

        if arg_error.is_none() && finish {
            for _ in 0..2 {
                if self.tabs[i].active_cmd.is_none() {
                    break;
                }
                let enter_task = self.feed_command(StepInput::Enter);
                let _ = self.drive_headless_task(enter_task);
            }
        }

        let mut output: Vec<String> = Vec::new();
        if self.command_line.history.len() > hist_before {
            for entry in &self.command_line.history[hist_before..] {
                if !matches!(entry.kind, crate::ui::command_line::EntryKind::Command) {
                    output.push(entry.text.clone());
                }
            }
        }

        let had_cmd_error = self.command_line.error_revision != err_rev_before;
        let incomplete_meta = if finish && self.tabs[i].active_cmd.is_some() {
            let meta = self.tabs[i].active_cmd.as_deref().map(active_command_metadata);
            let cancel_task = self.control_cancel();
            let _ = self.drive_headless_task(cancel_task);
            meta
        } else {
            None
        };

        if let Some(e) = arg_error {
            if self.tabs[i].active_cmd.is_some() {
                let cancel_task = self.control_cancel();
                let _ = self.drive_headless_task(cancel_task);
            }
            if self.tabs[i].history.undo_stack.len() > undo_before {
                while self.tabs[i].history.undo_stack.len() > undo_before + 1 {
                    self.discard_last_undo_entry(i);
                }
            }
            return Err(e);
        }

        let after_handles: rustc_hash::FxHashSet<u64> = self.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle.value())
            .collect();
        let mutated = self.tabs[i].edit_revision != before_rev
            || self.tabs[i].history.undo_stack.len() > undo_before + 1
            || after_handles != before_handles;
        self.finish_pending_history(i);
        if mutated {
            // Every entry the request made is one undo step. Dropping all
            // but the first lost the command's own change (#5328).
            self.tabs[i].history.join_entries_from(undo_before);
        } else if self.tabs[i].history.undo_stack.len() == undo_before + 1 {
            self.discard_last_undo_entry(i);
        }

        let mut created_raw: Vec<u64> = after_handles
            .iter()
            .copied()
            .filter(|h| !before_handles.contains(h))
            .collect();
        created_raw.sort_unstable();
        let handles: Vec<String> = created_raw.iter().map(|h| format!("{h:X}")).collect();
        let deleted = before_handles.difference(&after_handles).count();
        self.refresh_properties();

        if had_cmd_error {
            let msg = self
                .command_line
                .last_error
                .clone()
                .unwrap_or_else(|| format!("Command '{name}' reported an error"));
            let mut err = failure("command_error", msg);
            err["command"] = json!(name);
            err["output"] = json!(output);
            return Err(err);
        }
        if let Some(meta) = incomplete_meta {
            let mut err = failure(
                "command_incomplete",
                format!("Command '{name}' still expected input after args and was cancelled"),
            );
            err["command"] = json!(name);
            err["expected"] = meta;
            err["output"] = json!(output);
            return Err(err);
        }

        let active_command = self.tabs[i].active_cmd.as_deref().map(active_command_metadata);
        self.set_control_result(json!({
            "command": name,
            "handles": handles,
            "created": handles.len(),
            "deleted": deleted,
            "output": output,
            "active_command": active_command,
        }));
        Ok(Task::none())
    }
}
mod actions;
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
    paint_raster_edges, shade_plot_dpi, shaded_viewport_rasters, ShadedViewportPlot,
};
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
mod tests {
    use crate::ui::messages::LayoutMsg;
    use super::*;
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
    #[test]
    fn plugin_panel_surface_ops_pass_the_control_envelope() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        // plugin_panels is a query: no request_id, no document_id.
        let read = request(&mut app, json!({"op":"plugin_panels"}));
        assert_eq!(read["ok"], true, "{read}");
        assert!(read["panels"].is_array(), "{read}");
        // plugin_panel_action carries a request_id (idempotent replay) but
        // needs no document_id — panel surfaces are app-level state.
        let payload = json!({
            "op":"plugin_panel_action","request_id":"env-1",
            "panel_id":"nobody:here","element":1,"kind":"node_activated"
        });
        let act = request(&mut app, payload.clone());
        assert_eq!(act["ok"], false, "{act}");
        assert!(
            act["error"]
                .as_str()
                .unwrap_or("")
                .contains("unknown panel"),
            "the envelope must let the action reach the facade: {act}"
        );
        // The same request_id replays the cached response (no double fire).
        let replay = request(&mut app, payload);
        assert_eq!(replay, act, "replay returns the cached response");
    }

    /// `"chain": false` keeps a run to one command: words REGEN does not
    /// take stay unconsumed instead of starting CIRCLE.
    #[test]
    fn run_without_chain_runs_one_command() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let count =
            |app: &OpenCADStudio| app.tabs[app.active_tab].scene.session.document.entities().count();
        let one = request(
            &mut app,
            json!({"op":"run","cmd":"REGEN CIRCLE 0,0 5","chain":false}),
        );
        assert_eq!(count(&app), 0, "{one}");
        assert_eq!(app.command_line.unconsumed, ["CIRCLE", "0,0", "5"]);
        request(&mut app, json!({"op":"run","cmd":"REGEN CIRCLE 0,0 5"}));
        assert_eq!(
            count(&app),
            1,
            "a chained line still starts the next command"
        );
    }

    #[test]
    fn edits_reach_an_inactive_document_without_switching_tabs() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let target = app.tabs[app.active_tab].id;
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let visible = app.active_tab;
        let revision = |app: &OpenCADStudio| {
            app.tabs
                .iter()
                .find(|t| t.id == target)
                .unwrap()
                .edit_revision
        };
        let send = |app: &mut OpenCADStudio, mut req: Value| {
            req["protocol"] = json!(1);
            req["document_id"] = json!(target);
            req["revision"] = json!(revision(app));
            req["client_id"] = json!("test");
            req["request_id"] = json!(format!("bg-{}", app.control.serial));
            app.control_request(req).0
        };
        let created = send(
            &mut app,
            json!({"op":"entities_create","entities":[{"type":"Line","start":[0,0],"end":[5,0]}]}),
        );
        assert_eq!(created["ok"], true, "{created}");
        assert_eq!(app.active_tab, visible, "the visible tab must not change");
        let count = |app: &OpenCADStudio, id: u64| {
            let tab = app.tabs.iter().find(|t| t.id == id).unwrap();
            tab.scene.session.document.entities().count()
        };
        assert_eq!(count(&app, target), 1);
        assert_eq!(count(&app, app.tabs[visible].id), 0);
        let records = send(&mut app, json!({"op":"entities"}));
        assert_eq!(records["ok"], true, "{records}");
        assert_eq!(send(&mut app, json!({"op":"undo"}))["ok"], true);
        assert_eq!(count(&app, target), 0);
        assert_eq!(app.active_tab, visible);
        let run = send(&mut app, json!({"op":"run","cmd":"LINE 0,0 1,1"}));
        assert_eq!(run["code"], "document_not_active", "{run}");
    }

    #[test]
    fn qsave_completion_reports_clean_document_state() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        assert_eq!(
            request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}))["status"],
            "completed"
        );
        let path = std::env::temp_dir().join(format!(
            "ocs_qsave_state_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let _ = std::fs::remove_file(&path);
        let saved = request(&mut app, json!({"op":"save","path":path,"overwrite":true}));
        assert_eq!(saved["ok"], true, "{saved}");
        assert_eq!(
            request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}))["status"],
            "completed"
        );
        let qsave = request(&mut app, json!({"op":"run","cmd":"QSAVE"}));
        assert_eq!(qsave["status"], "completed", "{qsave}");
        let document_id = qsave["state"]["document_id"].as_u64().unwrap();
        let dirty = qsave["state"]["documents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|document| document["id"].as_u64() == Some(document_id))
            .and_then(|document| document["dirty"].as_bool());
        assert_eq!(dirty, Some(false), "{qsave}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn qsave_save_failure_settles_instead_of_hanging() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        assert_eq!(
            request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}))["status"],
            "completed"
        );
        let dir = std::env::temp_dir().join(format!(
            "ocs_qsave_fail_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("blocked.dwg");
        let saved = request(&mut app, json!({"op":"save","path":path,"overwrite":true}));
        assert_eq!(saved["ok"], true, "{saved}");
        // A directory at the target path makes the next write fail
        // deterministically; the operation must settle as failed instead of
        // waiting forever on its task counter.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(
            request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}))["status"],
            "completed"
        );
        let qsave = request(&mut app, json!({"op":"run","cmd":"QSAVE"}));
        assert_eq!(qsave["status"], "failed", "{qsave}");
        assert!(
            qsave["error"]
                .as_str()
                .is_some_and(|error| !error.is_empty()),
            "{qsave}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windowed_save_with_allow_lossy_does_not_wait_for_the_loss_dialog() {
        // DWG R2000 cannot store drawing properties; a script that acknowledged
        // losses with allow_lossy must not be parked behind the confirmation.
        for allow_lossy in [false, true] {
            let mut app = OpenCADStudio::new_for_test();
            app.windows.main_window = Some(iced::window::Id::unique());
            assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
            let i = app.active_tab;
            app.tabs[i].scene.session.document.summary_info.custom_properties =
                vec![("Client".into(), "ACME".into())];
            let path = std::env::temp_dir().join(format!(
                "ocs_allow_lossy_{}_{allow_lossy}.dwg",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&path);
            let _ = request(
                &mut app,
                json!({"op":"save","path":path,"overwrite":true,
                       "target_version":"2000","allow_lossy":allow_lossy}),
            );
            assert_eq!(
                app.active_modal == Some(crate::app::ModalKind::ConversionLoss),
                !allow_lossy,
                "allow_lossy={allow_lossy}"
            );
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn windowed_save_with_allow_lossy_still_asks_before_a_converter_loses_content() {
        // allow_lossy only waives the drawing-properties warning; a converter
        // target keeps its parked loss prompt.
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.summary_info.custom_properties =
            vec![("Client".into(), "ACME".into())];
        // IFCX has no ray: a real converter loss.
        app.tabs[i]
            .scene
            .session.document
            .add_entity(document::entities::EntityType::Ray(
                document::entities::Ray::new(
                    document::types::Vector3::ZERO,
                    document::types::Vector3::UNIT_X,
                ),
            ))
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "ocs_allow_lossy_converter_{}.ifcx",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let _ = request(
            &mut app,
            json!({"op":"save","path":path,"overwrite":true,"allow_lossy":true}),
        );
        let asked = app.active_modal == Some(crate::app::ModalKind::IfccadAlphaWarning);
        let _ = std::fs::remove_file(&path);
        assert!(asked, "converter target must still ask");
    }

    #[test]
    fn capture_parks_for_the_next_frame_then_finishes_with_its_result() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let path = std::env::temp_dir().join(format!("ocs-capture-frame-{}.png", session_id()));
        let state = app.control_state();
        let parked = app
            .control_request(json!({
                "protocol":1,
                "op":"capture",
                "request_id":"cap-frame",
                "document_id": state["document_id"],
                "revision": state["revision"],
                "path": path.to_string_lossy(),
            }))
            .0;
        assert_eq!(parked["status"], "accepted", "{parked}");
        assert!(
            app.control.capture_frame_pending,
            "capture should wait for a frame"
        );
        let running = app
            .control_request(json!({"op":"operation","request_id":"cap-frame"}))
            .0;
        assert_eq!(running["status"], "running", "{running}");

        let _frame_task = app.on_control_capture_frame(true);
        assert!(!app.control.capture_frame_pending);
        let screenshot =
            iced::window::Screenshot::new(vec![0u8; 4 * 4 * 4], iced::Size::new(4, 4), 1.0);
        app.control_screenshot(path.to_string_lossy().into_owned(), Some(screenshot));
        let done = app
            .control_request(json!({"op":"operation","request_id":"cap-frame"}))
            .0;
        assert_eq!(done["status"], "completed", "{done}");
        assert_eq!(done["result"]["waited_for_frame"], true, "{done}");
        assert_eq!(done["result"]["width"], 4, "{done}");
        assert!(path.exists(), "capture should be written");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn control_stepwise_drawing_undo_and_properties() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(
            request(&mut app, json!({"op":"new"}))["status"],
            "completed"
        );
        let started = request(&mut app, json!({"op":"start","cmd":"LINE"}));
        assert_eq!(started["status"], "waiting_input");
        assert!(started["state"]["command"]["accepts"]
            .as_array()
            .unwrap()
            .contains(&json!("point")));
        assert_eq!(
            started["state"]["command"]["input_example"]["kind"],
            "point"
        );
        assert_eq!(
            request(
                &mut app,
                json!({"op":"input","kind":"point","point":[0.,0.,0.]})
            )["ok"],
            true
        );
        assert_eq!(
            request(
                &mut app,
                json!({"op":"input","kind":"point","point":[10.,0.,0.]})
            )["ok"],
            true
        );
        assert_eq!(
            request(&mut app, json!({"op":"input","kind":"enter"}))["status"],
            "completed"
        );
        assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 1);
        request(&mut app, json!({"op":"select","type":"LINE"}));
        assert!(!app.control_properties()["sections"]
            .as_array()
            .unwrap()
            .is_empty());
        let changed = request(&mut app, json!({"op":"property","field":"color","value":1}));
        assert_eq!(changed["ok"], true, "{changed}");
        assert_eq!(
            app.tabs[app.active_tab]
                .scene
                .session.document
                .entities()
                .next()
                .unwrap()
                .common()
                .color
                .index(),
            Some(1)
        );
        assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
        assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 1);
        request(&mut app, json!({"op":"undo"}));
        assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 0);
    }
    #[test]
    fn control_dynamic_text_reads_back_in_every_length_format() {
        use crate::app::block_parameter_properties::parse_value;
        use crate::entities::common::{set_unit_context, UnitContext};

        set_unit_context(UnitContext {
            lunits: 5,
            luprec: 4,
            ..Default::default()
        });
        assert_eq!(parse_value("5 3/4"), Some(5.75));
        set_unit_context(UnitContext {
            lunits: 1,
            luprec: 2,
            ..Default::default()
        });
        assert!((parse_value("1.25e+06").unwrap() - 1_250_000.).abs() < 1e-6);
        assert_eq!(parse_value("10+2"), Some(12.0));
    }

    #[test]
    fn control_property_reads_dynamic_rows_as_scalars_and_sets_them_by_id() {
        use crate::scene::block_actions as actions;
        use crate::scene::block_distance_parameter as distance;
        use document::entities::{Insert, Line};
        use document::types::Vector3;
        use document::EntityType;

        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        scene.define_block_raw(
            "DYN_PROPS",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_X,
            ))],
        );
        let definition = scene
            .session.document
            .block_records
            .get("DYN_PROPS")
            .unwrap()
            .handle;
        let member = scene
            .session.document
            .block_records
            .get("DYN_PROPS")
            .unwrap()
            .entity_handles[0];
        let doc = &mut scene.session.document;
        let parameter = distance::create(
            doc,
            definition,
            distance::Kind::XY,
            Vector3::ZERO,
            Vector3::new(10., 20., 0.),
            Vector3::new(10., 20., 0.),
        )
        .unwrap();
        actions::create(
            doc,
            definition,
            actions::Kind::Move,
            parameter,
            &[member],
            glam::DVec3::ZERO,
        )
        .unwrap();
        let reference =
            scene.add_entity(EntityType::Insert(Box::new(Insert::new("DYN_PROPS", Vector3::ZERO))));
        assert_eq!(
            request(&mut app, json!({"op":"select","type":"INSERT"}))["ok"],
            true
        );
        assert_eq!(app.tabs[i].selected_handle, Some(reference));

        let rows = |app: &mut OpenCADStudio| {
            let read = request(app, json!({"op":"properties"}));
            assert_eq!(read["ok"], true, "{read}");
            let custom = read["sections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|section| section["title"] == "Custom")
                .unwrap_or_else(|| panic!("no Custom group: {read}"));
            custom["properties"].as_array().unwrap().clone()
        };
        let custom = rows(&mut app);
        let numeric: Vec<_> = custom
            .iter()
            .filter(|row| row["kind"] == "number")
            .collect();
        assert_eq!(numeric.len(), 2, "{custom:?}");
        let mut ids = std::collections::BTreeSet::new();
        for row in &numeric {
            let value = row["value"]
                .as_str()
                .unwrap_or_else(|| panic!("scalar value expected: {row}"));
            assert!(value.parse::<f64>().is_ok(), "{row}");
            assert!(
                !value.contains("BlockParameterKey"),
                "debug text reached the value: {row}"
            );
            let id = row["id"]
                .as_str()
                .unwrap_or_else(|| panic!("id expected: {row}"));
            assert!(id.starts_with("dyn_"), "dynamic id expected: {row}");
            assert!(ids.insert(id.to_string()), "duplicate id {id}: {custom:?}");
            assert!(row["component"].is_string(), "{row}");
            assert!(row["parameter"].is_string(), "{row}");
        }
        let x = numeric
            .iter()
            .copied()
            .find(|row| row["component"] == "X")
            .expect("X component row")
            .clone();
        let depth = app.tabs[i].history.undo_stack.len();
        let changed = request(&mut app, json!({"op":"property","field":x["id"],"value":3}));
        assert_eq!(changed["ok"], true, "{changed}");
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
        let after = rows(&mut app);
        let value = after
            .iter()
            .find(|row| row["id"] == x["id"])
            .and_then(|row| row["value"].as_str())
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap();
        assert!((value - 3.0).abs() < 1e-6, "{value} {after:?}");
        let other = after
            .iter()
            .find(|row| row["id"] != x["id"] && row["kind"] == "number")
            .and_then(|row| row["value"].as_str())
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap();
        assert!((other - 20.0).abs() < 1e-6, "{other}");

        // The text a row prints is accepted back unchanged, even when the
        // drawing writes lengths as fractions.
        app.tabs[i].scene.session.document.header.linear_unit_format = 5;
        app.tabs[i].scene.session.document.header.linear_unit_precision = 4;
        let set = request(
            &mut app,
            json!({"op":"property","field":x["id"],"value":5.75}),
        );
        assert_eq!(set["ok"], true, "{set}");
        let printed = rows(&mut app)
            .iter()
            .find(|row| row["id"] == x["id"])
            .and_then(|row| row["value"].as_str())
            .map(str::to_owned)
            .unwrap();
        assert_eq!(printed, "5 3/4");
        let echoed = request(
            &mut app,
            json!({"op":"property","field":x["id"],"value":printed}),
        );
        assert_eq!(echoed["ok"], true, "{echoed}");
        let kept = rows(&mut app)
            .iter()
            .find(|row| row["id"] == x["id"])
            .cloned()
            .unwrap();
        assert_eq!(kept["value"], "5 3/4");
    }

    #[test]
    fn control_property_sets_dynamic_visibility_with_tooltip() {
        use crate::scene::block_visibility;
        use document::entities::{Insert, Line};
        use document::types::Vector3;
        use document::EntityType;

        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        scene.define_block_raw(
            "VISIBILITY_TEST",
            Vector3::ZERO,
            vec![
                EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 5.0, 0.0, 0.0)),
                EntityType::Line(Line::from_coords(0.0, 3.0, 0.0, 5.0, 3.0, 0.0)),
            ],
        );
        let definition = scene.session.document.block_records.get("VISIBILITY_TEST").unwrap();
        let owner = definition.handle;
        let first = definition.entity_handles[0];
        let second = definition.entity_handles[1];
        let parameter =
            block_visibility::create(&mut scene.session.document, owner, Vector3::ZERO).unwrap();
        let other =
            block_visibility::add_state(&mut scene.session.document, parameter, "Other", 0).unwrap();
        assert_eq!(other, 1);
        block_visibility::set_visible(&mut scene.session.document, parameter, 0, &[second], false);
        block_visibility::set_visible(&mut scene.session.document, parameter, other, &[first], false);
        block_visibility::finish_editing(&mut scene.session.document, owner);
        let reference = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "VISIBILITY_TEST",
            Vector3::ZERO,
        ))));
        let selected = request(&mut app, json!({"op":"select","type":"INSERT"}));
        assert_eq!(selected["ok"], true, "{selected}");
        assert_eq!(app.tabs[i].selected_handle, Some(reference));
        let depth = app.tabs[i].history.undo_stack.len();

        let changed = request(
            &mut app,
            json!({"op":"property","field":"dyn_visibility","value":"Other"}),
        );
        assert_eq!(changed["ok"], true, "{changed}");
        let doc = &app.tabs[i].scene.session.document;
        let EntityType::Insert(insert) = doc.get_entity(reference).unwrap() else {
            panic!("expected the block reference");
        };
        assert_ne!(insert.block_name, "VISIBILITY_TEST");
        let visible: Vec<_> = doc
            .entities_in_block(&insert.block_name)
            .filter(|entity| !entity.common().invisible)
            .collect();
        assert_eq!(visible.len(), 1);
        let EntityType::Line(line) = visible[0] else {
            panic!("expected the alternative line");
        };
        assert_eq!(line.start.y, 3.0);
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
        let row = OpenCADStudio::visibility_property(doc, reference).unwrap();
        let row = property_json(&row);
        assert_eq!(row["kind"], "choice");
        assert_eq!(row["value"], "Other");
        assert_eq!(row["options"], json!(["VisibilityState0", "Other"]));

        let invalid = request(
            &mut app,
            json!({"op":"property","field":"dyn_visibility","value":"Missing"}),
        );
        assert_eq!(invalid["code"], "invalid_choice", "{invalid}");
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
        assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
        let EntityType::Insert(insert) = app.tabs[i].scene.session.document.get_entity(reference).unwrap()
        else {
            panic!("expected the restored block reference");
        };
        assert_eq!(insert.block_name, "VISIBILITY_TEST");
        let row =
            OpenCADStudio::visibility_property(&app.tabs[i].scene.session.document, reference).unwrap();
        assert_eq!(property_json(&row)["value"], "VisibilityState0");
    }
    #[test]
    fn selection_changes_are_published_to_the_event_stream() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let handle = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_string();
        let before = app.control_state()["selection_revision"].as_u64().unwrap();
        let selected = app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
        assert_eq!(selected["ok"], true, "{selected}");
        let state = app.control_state();
        assert_eq!(
            state["selection_revision"].as_u64().unwrap(),
            before + 1,
            "selection revision should increment once: {state}"
        );
        assert!(
            state["selection"]
                .as_array()
                .unwrap()
                .contains(&json!(handle)),
            "{state}"
        );
        let events = app.control_request(json!({"op":"events"})).0;
        let last = events["events"].as_array().unwrap().last().unwrap();
        assert_eq!(last["kind"], "selection", "{events}");
        assert_eq!(last["document_id"], state["document_id"], "{events}");
        assert!(
            last["selection"]
                .as_array()
                .unwrap()
                .contains(&json!(handle)),
            "{events}"
        );
    }

    /// The counter is the only staleness signal a client has: it has to move on
    /// every selection change made through the control surface, not only on the
    /// ones that happened to pass through `automation_op`'s wrapper.
    #[test]
    fn a_control_select_moves_the_selection_revision_when_the_set_changes() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
        let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["handle"].as_str().unwrap().to_string())
            .collect();
        let revision =
            |app: &OpenCADStudio| app.control_state()["selection_revision"].as_u64().unwrap();

        let before = revision(&app);
        request(&mut app, json!({"op":"select","handles":[&lines[0]]}));
        let first = revision(&app);
        assert!(
            first > before,
            "the first select left the counter at {first}"
        );

        request(&mut app, json!({"op":"select","handles":[&lines[1]]}));
        let second = revision(&app);
        assert!(
            second > first,
            "the second select left the counter at {second}"
        );

        request(&mut app, json!({"op":"select","clear":true}));
        assert!(
            revision(&app) > second,
            "clearing the selection left the counter at {}",
            revision(&app)
        );
    }

    /// An object fed one at a time joins the set, as a click on it does.
    #[test]
    fn entity_input_at_a_selection_prompt_adds_the_object() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 2"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 20,0 2"}));
        let found = request(&mut app, json!({"op":"query","type":"Circle"}));
        let handles: Vec<String> =
            (0..2).map(|k| found["entities"][k]["handle"].as_str().unwrap().to_string()).collect();
        for command in ["REVOLVE", "EXTRUDE", "MOVE"] {
            request(&mut app, json!({"op":"select","clear":true}));
            request(&mut app, json!({"op":"start","cmd":command}));
            for (k, handle) in handles.iter().enumerate() {
                let fed = request(&mut app, json!({"op":"input","kind":"entity","handle":handle,"point":[2,0,0]}));
                assert_eq!(fed["ok"], true, "{command}: {fed}");
                assert_eq!(fed["state"]["selection"].as_array().unwrap().len(), k + 1, "{command}: {fed}");
            }
            let next = request(&mut app, json!({"op":"input","kind":"enter"}));
            assert_eq!(next["status"], "waiting_input", "{command}: {next}");
            request(&mut app, json!({"op":"cancel"}));
        }
    }

    /// A selection prompt used to take its set only from the scene selection:
    /// a caller had to select first, then say "selection", and had no way to
    /// name the handles it meant. `handles` on the input request closes that.
    #[test]
    fn selection_input_can_name_the_handles_the_prompt_should_receive() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let handle = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_string();

        request(&mut app, json!({"op":"run","cmd":"ALIGN"}));
        let malformed = request(
            &mut app,
            json!({"op":"input","kind":"selection","handles":["NOTHEX"]}),
        );
        assert_eq!(malformed["ok"], false, "{malformed}");
        assert_eq!(malformed["code"], "invalid_handle", "{malformed}");
        let absent = request(
            &mut app,
            json!({"op":"input","kind":"selection","handles":["FFFF"]}),
        );
        assert_eq!(absent["ok"], false, "{absent}");
        assert_eq!(absent["code"], "entity_absent", "{absent}");

        let fed = request(
            &mut app,
            json!({"op":"input","kind":"selection","handles":[&handle]}),
        );
        assert_eq!(fed["ok"], true, "{fed}");
        request(&mut app, json!({"op":"input","kind":"enter"}));
        request(
            &mut app,
            json!({"op":"input","kind":"point","point":[0,0,0]}),
        );
        request(
            &mut app,
            json!({"op":"input","kind":"point","point":[5,5,0]}),
        );
        let applied = request(&mut app, json!({"op":"input","kind":"enter"}));
        assert_eq!(applied["ok"], true, "{applied}");

        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(line) = document
            .get_entity(document::Handle::new(
                u64::from_str_radix(&handle, 16).unwrap(),
            ))
            .unwrap()
        else {
            panic!("expected the line");
        };
        assert_eq!(
            line.start,
            document::types::Vector3::new(5.0, 5.0, 0.0),
            "the alignment translated the named handle, not the scene selection"
        );
    }

    /// A pick with no command running applies the two rules a pick has: a
    /// plain click adds to the set, Shift-click takes away. The audit
    /// recorded Shift-click as "not additive" and a plain click as
    /// replacing the set — the first is what Shift means, the second would
    /// be a defect, so both are pinned here.
    #[test]
    fn plain_clicks_accumulate_and_shift_click_removes() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        for y in [0.0, 4.0, 8.0] {
            request(
                &mut app,
                json!({"op":"run","cmd":format!("LINE 0,{y} 10,{y}")}),
            );
        }
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 900.0);
        app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
            glam::DVec3::new(-2.0, -2.0, 0.0),
            glam::DVec3::new(12.0, 10.0, 0.0),
            1600.0 / 900.0,
        );
        let click = |app: &mut OpenCADStudio, y: f64, modifiers: &str| {
            let r = request(
                app,
                json!({"op":"click","point":[2.0,y,0.0],"modifiers":modifiers}),
            );
            assert_eq!(r["ok"], true, "{r}");
            app.tabs[app.active_tab]
                .scene
                .selected_handles_in_order()
                .len()
        };
        assert_eq!(click(&mut app, 0.0, ""), 1, "the first plain click picks");
        assert_eq!(click(&mut app, 4.0, ""), 2, "a second plain click adds");
        assert_eq!(click(&mut app, 0.0, "shift"), 1, "Shift-click takes away");
        assert_eq!(
            click(&mut app, 8.0, "shift"),
            1,
            "Shift-click on an unselected line leaves the set alone"
        );
        assert_eq!(
            click(&mut app, 8.0, ""),
            2,
            "the set accumulates afterwards"
        );

        // PICKADD 0 swaps the plain pick's rule to replace, and Shift becomes
        // the toggle that puts an unselected object into the set.
        app.prefs.pick_add = false;
        assert_eq!(click(&mut app, 0.0, ""), 1, "PICKADD 0 replaces");
        assert_eq!(
            click(&mut app, 4.0, "shift"),
            2,
            "PICKADD 0 Shift-click adds an unselected line"
        );
        assert_eq!(
            click(&mut app, 4.0, "shift"),
            1,
            "and the next one takes it back"
        );
    }

    /// A region capture frames the camera from `bounds`; without them there is
    /// nothing to frame and the frame silently stays where the last one left
    /// it, which reads as "bounds were ignored". The shape is refused up front,
    /// before the GUI check, so a headless caller gets the reason too.
    #[test]
    fn a_region_capture_without_bounds_is_refused_by_name() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let r = request(
            &mut app,
            json!({"op":"capture","path":"x.png","view":"region"}),
        );
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["code"], "invalid_request", "{r}");
        let r = request(
            &mut app,
            json!({"op":"capture","path":"x.png","view":"region","bounds":[-1,-1,1,1]}),
        );
        assert_eq!(
            r["code"], "gui_required",
            "well-formed, only the window is missing: {r}"
        );
    }

    /// CPCONSTRAINT's point pick resolves against the addressable points in
    /// the drawing, exactly: a line endpoint fed as a world point is taken,
    /// while the centre of the very circle being constrained is not (the
    /// target is excluded from its own pick, and nothing else is there). The
    /// audit read the second case as "a snap the drawing plainly has is
    /// invisible" after feeding the circle's own centre.
    #[test]
    fn a_center_point_constraint_resolves_an_exact_endpoint_and_refuses_the_targets_own_centre() {
        use crate::scene::parametric_constraints::ParametricScope;
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 5,5 2"}));
        let circle = request(&mut app, json!({"op":"query","type":"Circle"}))["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_string();
        let constraints = |app: &OpenCADStudio| {
            app.tabs[app.active_tab]
                .scene
                .parametric_constraint_set(ParametricScope::ModelSpace)
                .map_or(0, |set| set.constraints.len())
        };

        request(&mut app, json!({"op":"run","cmd":"CPCONSTRAINT"}));
        request(
            &mut app,
            json!({"op":"input","kind":"selection","handles":[&circle]}),
        );
        request(&mut app, json!({"op":"input","kind":"enter"}));
        let r = request(
            &mut app,
            json!({"op":"input","kind":"point","point":[5,5,0]}),
        );
        assert_eq!(r["ok"], false, "{r}");
        assert!(
            r["error"]
                .as_str()
                .unwrap_or("")
                .contains("didn't land on a point"),
            "{r}"
        );
        assert_eq!(
            constraints(&app),
            0,
            "the target's own centre is not a point pick"
        );

        request(&mut app, json!({"op":"run","cmd":"CPCONSTRAINT"}));
        request(
            &mut app,
            json!({"op":"input","kind":"selection","handles":[&circle]}),
        );
        request(&mut app, json!({"op":"input","kind":"enter"}));
        let r = request(
            &mut app,
            json!({"op":"input","kind":"point","point":[0,0,0]}),
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(
            constraints(&app),
            1,
            "the line's endpoint is a point pick; history: {:?}",
            app.command_line
                .history
                .iter()
                .map(|e| e.text.clone())
                .collect::<Vec<_>>()
        );
    }

    /// A snap is a cursor measurement: it answers for a point the pointer can
    /// stand on. Asked about a point outside the viewport it used to run the
    /// aperture test against a pixel far off the canvas and answer with a
    /// snap somewhere else entirely — the live session answered `Center` at
    /// `(0,0)` for a query at `(5,0)`. It now says the point is not in view.
    #[test]
    fn a_snap_outside_the_viewport_is_reported_as_such() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 5"}));
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1200.0, 900.0);
        app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
            glam::DVec3::new(-1.0, -1.0, 0.0),
            glam::DVec3::new(1.0, 1.0, 0.0),
            1200.0 / 900.0,
        );

        let r = request(&mut app, json!({"op":"snap","point":[5.0,0.0,0.0]}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["snap"], json!(null), "no measurement off-screen: {r}");
        assert_eq!(r["reason"], "point_outside_viewport", "{r}");

        let r = request(&mut app, json!({"op":"snap","point":[0.0,0.0,0.0]}));
        assert_ne!(r["snap"], json!(null), "in-view snaps still answer: {r}");
        assert_eq!(r.get("reason"), None, "{r}");
    }

    #[test]
    fn snap_inside_entered_viewport_projects_the_model_point_in_its_own_frame() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 7600000,5500000 7600010,5500000"}));
        let i = app.active_tab;
        let res = request(&mut app, json!({
            "op":"viewport_create","layout":"Layout1","rect":[20,20,220,140],
            "model_center":[7600000,5500000],"scale":1.0
        }));
        assert_eq!(res["ok"], true, "{res}");
        let handle = document::Handle::new(
            u64::from_str_radix(res["result"]["handle"].as_str().unwrap(), 16).unwrap(),
        );
        let scene = &mut app.tabs[i].scene;
        scene.set_current_layout("Layout1".to_owned());
        scene.selection.borrow_mut().view.vp_size = (1200.0, 900.0);
        scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
            glam::DVec3::ZERO,
            glam::DVec3::new(240.0, 160.0, 0.0),
            1200.0 / 900.0,
        );
        scene.session.active_viewport = Some(handle);
        app.snapper.snap_enabled = true;
        app.snapper.enabled.insert(crate::snap::SnapType::Endpoint);
        let hit = request(&mut app, json!({"op":"snap","point":[7600000,5500000,0]}));
        assert_eq!(hit["snap"], "Endpoint", "{hit}");
        assert_eq!(hit["world"], json!([7600000.0,5500000.0,0.0]));
        let off = request(&mut app, json!({"op":"snap","point":[7600500,5500000,0]}));
        assert_eq!(off["reason"], "point_outside_viewport", "{off}");
    }

    /// EDCONSTRAINT takes four point picks and only resolves them on the
    /// fourth, so a point that "is accepted" at picks one to three has not
    /// been judged yet. Exact endpoints go through; a point that is not an
    /// addressable point is refused when the fourth arrives.
    #[test]
    fn equal_distance_judges_its_points_on_the_fourth_pick() {
        use crate::scene::parametric_constraints::ParametricScope;
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
        let constraints = |app: &OpenCADStudio| {
            app.tabs[app.active_tab]
                .scene
                .parametric_constraint_set(ParametricScope::ModelSpace)
                .map_or(0, |set| set.constraints.len())
        };

        request(&mut app, json!({"op":"run","cmd":"EDCONSTRAINT"}));
        for point in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 5.0, 0.0]] {
            let r = request(&mut app, json!({"op":"input","kind":"point","point":point}));
            assert_eq!(r["ok"], true, "picks 1-3 are not judged yet: {r}");
        }
        assert_eq!(
            constraints(&app),
            0,
            "nothing is judged before the fourth pick"
        );
        let r = request(
            &mut app,
            json!({"op":"input","kind":"point","point":[10.0,5.0,0.0]}),
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(
            constraints(&app),
            1,
            "four exact endpoints make the constraint"
        );

        request(&mut app, json!({"op":"run","cmd":"EDCONSTRAINT"}));
        for point in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 5.0, 0.0]] {
            request(&mut app, json!({"op":"input","kind":"point","point":point}));
        }
        let r = request(
            &mut app,
            json!({"op":"input","kind":"point","point":[5.0,2.0,0.0]}),
        );
        assert_eq!(
            r["ok"], false,
            "a point on nothing is refused at the fourth: {r}"
        );
        assert_eq!(constraints(&app), 1);
    }

    /// A constraint handed a live selection set applies to it. The umbrella
    /// dispatches the type while the picks are still in place, so `Equal`
    /// must take the set rather than drop it and ask for first and second
    /// objects again; with nothing selected it still opens its own prompt.
    #[test]
    fn equal_constraint_takes_a_live_selection_set() {
        use crate::scene::parametric_constraints::ParametricScope;
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 4,5"}));
        let handles: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))
            ["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(handles.len(), 2);
        let constraints = |app: &OpenCADStudio| {
            app.tabs[app.active_tab]
                .scene
                .parametric_constraint_set(ParametricScope::ModelSpace)
                .map_or(0, |set| set.constraints.len())
        };
        let line_length = |app: &OpenCADStudio, handle: &str| {
            let document::EntityType::Line(line) = app.tabs[app.active_tab]
                .scene
                .session.document
                .get_entity(document::Handle::new(
                    u64::from_str_radix(handle, 16).unwrap(),
                ))
                .unwrap()
            else {
                panic!("expected a line");
            };
            (line.end - line.start).length()
        };

        let selected = request(
            &mut app,
            json!({"op":"select","handles":[&handles[0],&handles[1]]}),
        );
        assert_eq!(selected["ok"], true, "{selected}");
        let run = request(&mut app, json!({"op":"run","cmd":"GEOMCONSTRAINT E"}));
        assert_eq!(run["ok"], true, "{run}");
        assert_eq!(
            constraints(&app),
            1,
            "the live set makes the constraint; history: {:?}",
            app.command_line
                .history
                .iter()
                .map(|e| e.text.clone())
                .collect::<Vec<_>>()
        );
        assert!(
            (line_length(&app, &handles[1]) - 10.0).abs() < 1e-6,
            "the second object takes the first's length"
        );

        request(&mut app, json!({"op":"select","clear":true}));
        let empty = request(&mut app, json!({"op":"run","cmd":"ECONSTRAINT"}));
        assert_eq!(empty["status"], "waiting_input", "{empty}");
        assert!(
            empty["state"]["command"]["prompt"]
                .as_str()
                .unwrap_or("")
                .contains("Select first object"),
            "{empty}"
        );
    }

    /// `geometry_revision` is the staleness signal for drawing content: a
    /// selection, a cleared selection, an empty create or starting a command
    /// must leave it alone, or a caller cannot tell "the operation moved
    /// something" from "the operation was accepted". `REGEN` is the one
    /// command that moves the underlying epoch on purpose — regenerating the
    /// render caches is its whole contract — so it is pinned as the named
    /// exception rather than silently absorbed.
    #[test]
    fn geometry_revision_moves_only_when_the_drawing_changes() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let handle = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_string();
        let revision = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.epochs.geometry_epoch;
        let mut moved: Vec<(&str, u64)> = Vec::new();
        let mut check = |app: &mut OpenCADStudio, label: &'static str, before: u64| {
            let after = revision(app);
            if after != before {
                moved.push((label, after));
            }
            after
        };

        let mut rev = revision(&app);
        request(&mut app, json!({"op":"select","handles":[&handle]}));
        rev = check(&mut app, "read-only select", rev);
        request(&mut app, json!({"op":"select","handles":[&handle]}));
        rev = check(&mut app, "repeated select", rev);
        request(&mut app, json!({"op":"select","clear":true}));
        rev = check(&mut app, "clearing the selection", rev);
        request(&mut app, json!({"op":"run","cmd":"REDRAW"}));
        rev = check(&mut app, "REDRAW", rev);
        request(&mut app, json!({"op":"entities_create","entities":[]}));
        rev = check(&mut app, "an empty create", rev);
        let started = request(&mut app, json!({"op":"start","cmd":"RECTANG"}));
        assert_eq!(started["status"], "waiting_input", "{started}");
        rev = check(&mut app, "starting a command", rev);
        request(&mut app, json!({"op":"input","kind":"enter"}));
        assert!(moved.is_empty(), "geometry_revision moved for: {moved:?}");

        request(&mut app, json!({"op":"run","cmd":"REGEN"}));
        assert_ne!(
            revision(&app),
            rev,
            "REGEN regenerates the render epoch by its own contract"
        );
    }

    /// `changes` names what the operation altered. A constraint whose
    /// relation already holds leaves every referenced entity byte-identical,
    /// and naming those "Modified" is what made the audit read a phantom
    /// move out of `SYCONSTRAINT` and `TCONSTRAINT`; a real solve must still
    /// be named.
    #[test]
    fn changes_names_only_entities_whose_geometry_moved() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let flat = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_string();
        request(&mut app, json!({"op":"select","handles":[&flat]}));
        let satisfied = request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
        assert_eq!(satisfied["ok"], true, "{satisfied}");
        assert_eq!(
            satisfied["changes"],
            json!([]),
            "the line was already horizontal, so nothing moved: {satisfied}"
        );

        request(&mut app, json!({"op":"select","clear":true}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 4,9"}));
        let sloped = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .find(|handle| handle != &flat)
            .unwrap();
        request(&mut app, json!({"op":"select","handles":[&sloped]}));
        let solved = request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
        assert_eq!(solved["ok"], true, "{solved}");
        assert!(
            solved["changes"].as_array().is_some_and(|changes| changes
                .iter()
                .any(|change| change["handle"] == sloped.as_str() && change["kind"] == "Modified")),
            "a line the solver levelled is named: {solved}"
        );
    }

    /// A pickfirst selection is the selection `GCHIDE`/`GCSHOW` must act on;
    /// completing without touching it reports success for doing nothing.
    #[test]
    fn pickfirst_hide_and_show_apply_to_the_selected_constraint() {
        use crate::scene::parametric_constraints::ParametricScope;

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let handle = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_string();
        request(&mut app, json!({"op":"select","handles":[&handle]}));
        request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
        let id = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .and_then(|set| set.constraints.last())
            .map(|constraint| constraint.id)
            .expect("the horizontal constraint was created");
        assert!(app.tabs[app.active_tab]
            .scene
            .is_parametric_constraint_visible(ParametricScope::ModelSpace, id));

        let hidden = request(&mut app, json!({"op":"run","cmd":"GCHIDE"}));
        assert_eq!(hidden["ok"], true, "{hidden}");
        assert!(
            !app.tabs[app.active_tab]
                .scene
                .is_parametric_constraint_visible(ParametricScope::ModelSpace, id),
            "pickfirst GCHIDE hides the constraint on the selection: {hidden}"
        );

        let shown = request(&mut app, json!({"op":"run","cmd":"GCSHOW"}));
        assert_eq!(shown["ok"], true, "{shown}");
        assert!(
            app.tabs[app.active_tab]
                .scene
                .is_parametric_constraint_visible(ParametricScope::ModelSpace, id),
            "pickfirst GCSHOW shows it again: {shown}"
        );
    }

    /// The same pickfirst rule inside the definition editor, where the
    /// constraint lives in the definition's own scope.
    #[test]
    fn pickfirst_hide_applies_inside_the_definition_editor() {
        use crate::scene::parametric_constraints::ParametricScope;

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "HIDE_ME",
            document::types::Vector3::ZERO,
            vec![document::EntityType::Line(
                document::entities::Line::from_points(
                    document::types::Vector3::ZERO,
                    document::types::Vector3::UNIT_X,
                ),
            )],
        );
        let definition = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("HIDE_ME")
            .unwrap()
            .handle;
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(document::EntityType::Insert(
                Box::new(document::entities::Insert::new("HIDE_ME", document::types::Vector3::ZERO)),
            ))
            .unwrap();
        let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
        assert!(app.tabs[i].active_block_edit.is_some());
        let line = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("HIDE_ME")
            .unwrap()
            .entity_handles[0];
        request(
            &mut app,
            json!({"op":"select","handles":[format!("{:X}", line.value())]}),
        );
        request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
        let id = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::Block(definition))
            .and_then(|set| set.constraints.last())
            .map(|constraint| constraint.id)
            .expect("the horizontal constraint was created in the definition");
        assert!(app.tabs[i]
            .scene
            .is_parametric_constraint_visible(ParametricScope::Block(definition), id));

        let hidden = request(&mut app, json!({"op":"start","cmd":"GCHIDE"}));
        assert_eq!(hidden["ok"], true, "{hidden}");
        assert!(
            !app.tabs[i]
                .scene
                .is_parametric_constraint_visible(ParametricScope::Block(definition), id),
            "pickfirst GCHIDE inside the editor hides the definition constraint: {hidden}"
        );
    }

    /// `GCRESET` resets the constraint display of what it was given, not the
    /// whole space: another line's hidden indicator stays hidden. With nothing
    /// selected there is nothing to reset, so it refuses instead of quietly
    /// restoring the whole drawing.
    #[test]
    fn gcreset_resets_only_the_selected_constraint_display() {
        use crate::scene::parametric_constraints::ParametricScope;

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
        let handles: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))
            ["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();
        for handle in &handles {
            request(&mut app, json!({"op":"select","handles":[handle]}));
            request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
        }
        let ids: Vec<_> = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .unwrap()
            .constraints
            .iter()
            .map(|constraint| constraint.id)
            .collect();
        assert_eq!(ids.len(), 2);
        for handle in &handles {
            request(&mut app, json!({"op":"select","handles":[handle]}));
            request(&mut app, json!({"op":"run","cmd":"GCHIDE"}));
        }
        assert!(ids.iter().all(|id| !app.tabs[app.active_tab]
            .scene
            .is_parametric_constraint_visible(ParametricScope::ModelSpace, *id)));

        request(&mut app, json!({"op":"select","handles":[&handles[0]]}));
        request(&mut app, json!({"op":"run","cmd":"GCRESET"}));
        let scene = &app.tabs[app.active_tab].scene;
        assert!(
            scene.is_parametric_constraint_visible(ParametricScope::ModelSpace, ids[0]),
            "the selected constraint is shown again"
        );
        assert!(
            !scene.is_parametric_constraint_visible(ParametricScope::ModelSpace, ids[1]),
            "the unselected constraint stays hidden"
        );

        request(&mut app, json!({"op":"select","clear":true}));
        request(&mut app, json!({"op":"run","cmd":"GCRESET"}));
        assert!(
            !app.tabs[app.active_tab]
                .scene
                .is_parametric_constraint_visible(ParametricScope::ModelSpace, ids[1]),
            "no selection means no reset, so the remaining hidden indicator stays hidden"
        );
        let history = request(&mut app, json!({"op":"history"}));
        assert!(
            history["entries"].as_array().is_some_and(|entries| entries
                .iter()
                .any(|entry| entry["text"]
                    .as_str()
                    .is_some_and(|text| text.ends_with("No objects selected.")))),
            "the refusal says why nothing was reset: {history}"
        );

        request(&mut app, json!({"op":"run","cmd":"LINE 20,20 30,20"}));
        let bare = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .find(|handle| !handles.contains(handle))
            .unwrap();
        request(&mut app, json!({"op":"select","handles":[&bare]}));
        request(&mut app, json!({"op":"run","cmd":"GCRESET"}));
        let history = request(&mut app, json!({"op":"history"}));
        assert!(
            history["entries"].as_array().is_some_and(|entries| entries
                .iter()
                .any(|entry| entry["text"] == "No constraint indicators on the selection.")),
            "a selection with no constraints is not reported as a reset: {history}"
        );
    }

    /// A short constraint alias either applies what its prompt names or
    /// refuses with a reason; it may not answer success while changing
    /// nothing. A refused pick-first selection also leaves no command behind.
    #[test]
    fn constraint_aliases_act_on_the_selection_or_refuse() {
        use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,20 5"}));
        let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();
        let circle = request(&mut app, json!({"op":"query","type":"Circle"}))["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_string();
        let constraints = |app: &OpenCADStudio| {
            app.tabs[app.active_tab]
                .scene
                .parametric_constraint_set(ParametricScope::ModelSpace)
                .map(|set| {
                    set.constraints
                        .iter()
                        .map(|constraint| constraint.kind)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };

        // Two lines form a collinear pair, so the alias applies it.
        request(
            &mut app,
            json!({"op":"select","handles":[&lines[0], &lines[1]]}),
        );
        let colinear = request(&mut app, json!({"op":"run","cmd":"LCONSTRAINT"}));
        assert_eq!(colinear["ok"], true, "{colinear}");
        assert!(
            constraints(&app).contains(&ConstraintKind::Colinear),
            "LCONSTRAINT constrains the two picked lines: {colinear}"
        );

        // One line has no normal partner to relate to: refuse.
        request(&mut app, json!({"op":"select","handles":[&lines[0]]}));
        let short_normal = request(&mut app, json!({"op":"run","cmd":"NRCONSTRAINT"}));
        assert_eq!(
            short_normal["ok"], false,
            "NRCONSTRAINT must refuse rather than report success with no change: {short_normal}"
        );
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "a refused pick-first selection leaves no command waiting"
        );

        // A line and a circle are a normal pair, so the alias applies it.
        request(
            &mut app,
            json!({"op":"select","handles":[&lines[0], &circle]}),
        );
        let normal = request(&mut app, json!({"op":"run","cmd":"NRCONSTRAINT"}));
        assert_eq!(normal["ok"], true, "{normal}");
        assert!(
            constraints(&app).contains(&ConstraintKind::Normal),
            "NRCONSTRAINT constrains the picked line and circle: {normal}"
        );

        // A single entity is all the midpoint alias needs to ask for its
        // point, and asking is not a silent completion.
        request(&mut app, json!({"op":"select","handles":[&lines[1]]}));
        let midpoint = request(&mut app, json!({"op":"run","cmd":"MPCONSTRAINT"}));
        assert_eq!(midpoint["status"], "waiting_input", "{midpoint}");
        assert!(app.tabs[app.active_tab].active_cmd.is_some());
        app.tabs[app.active_tab].active_cmd = None;

        // Two objects are more than the point-on-curve alias can place a
        // point against, so it refuses instead of answering success.
        request(
            &mut app,
            json!({"op":"select","handles":[&lines[0], &circle]}),
        );
        let on_curve = request(&mut app, json!({"op":"run","cmd":"OCCONSTRAINT"}));
        assert_eq!(
            on_curve["ok"], false,
            "OCCONSTRAINT must refuse a two-object pick: {on_curve}"
        );
        assert!(app.tabs[app.active_tab].active_cmd.is_none());

        // The distance alias takes one object; two is a refusal.
        request(
            &mut app,
            json!({"op":"select","handles":[&lines[0], &lines[1]]}),
        );
        let distance = request(&mut app, json!({"op":"run","cmd":"DCONSTRAINT"}));
        assert_eq!(
            distance["ok"], false,
            "DCONSTRAINT must refuse two objects rather than report success: {distance}"
        );
        assert!(app.tabs[app.active_tab].active_cmd.is_none());

        // With nothing picked it asks for the objects instead.
        request(&mut app, json!({"op":"select","clear":true}));
        let distance_prompt = request(&mut app, json!({"op":"run","cmd":"DCONSTRAINT"}));
        assert_eq!(
            distance_prompt["status"], "waiting_input",
            "{distance_prompt}"
        );
        app.tabs[app.active_tab].active_cmd = None;

        // One object the distance alias cannot measure: refuse, and name the
        // objects it does accept.
        request(&mut app, json!({"op":"run","cmd":"POINT 5,5"}));
        let point = request(&mut app, json!({"op":"query","type":"Point"}))["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_string();
        request(&mut app, json!({"op":"select","handles":[&point]}));
        let unmeasurable = request(&mut app, json!({"op":"run","cmd":"DCONSTRAINT"}));
        assert_eq!(
            unmeasurable["ok"], false,
            "DCONSTRAINT must refuse an object it cannot measure: {unmeasurable}"
        );
        assert!(app.tabs[app.active_tab].active_cmd.is_none());

        // The perpendicular and tangent aliases also refuse a wrong count
        // instead of reporting success with nothing applied.
        for cmd in ["QCONSTRAINT", "TCONSTRAINT"] {
            request(&mut app, json!({"op":"select","handles":[&lines[0]]}));
            let refused = request(&mut app, json!({"op":"run","cmd":cmd}));
            assert_eq!(
                refused["ok"], false,
                "{cmd} must refuse one object: {refused}"
            );
            assert!(app.tabs[app.active_tab].active_cmd.is_none());
        }

        // A refusal must not leave the symmetric command mid-flight.
        request(
            &mut app,
            json!({"op":"select","handles":[&lines[0], &lines[1]]}),
        );
        let symmetric = request(&mut app, json!({"op":"run","cmd":"SYCONSTRAINT"}));
        assert_eq!(symmetric["ok"], false, "{symmetric}");
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "a failed symmetric pick cancels the command instead of leaving it waiting: {symmetric}"
        );

        // A pair those two aliases cannot constrain at all: one line and one
        // point. The count is right, the objects are not.
        for cmd in ["QCONSTRAINT", "TCONSTRAINT"] {
            request(
                &mut app,
                json!({"op":"select","handles":[&point, &lines[0]]}),
            );
            let refused = request(&mut app, json!({"op":"run","cmd":cmd}));
            assert_eq!(
                refused["ok"], false,
                "{cmd} must refuse a pair it cannot constrain: {refused}"
            );
            assert!(
                app.tabs[app.active_tab].active_cmd.is_none(),
                "a failed {cmd} pick leaves no command waiting for another pick: {refused}"
            );
        }
    }

    /// `DCFORM` converts the selected dimensional constraint and the record
    /// reads back the form it now uses; a selection without one is refused
    /// rather than reported as a change.
    #[test]
    fn dcform_converts_the_selected_dimensional_constraint() {
        use crate::command::CmdResult;
        use crate::scene::parametric_constraints::{
            ConstraintKind, ParametricRef, ParametricScope,
        };

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 40,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,10 10,10"}));
        let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();
        let line = document::Handle::new(u64::from_str_radix(&lines[0], 16).unwrap());
        let task = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::ZERO,
            second_point: glam::DVec3::new(40.0, 0.0, 0.0),
            location: glam::DVec3::new(20.0, -10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: "d1".to_string(),
            expression: "40".to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();
        let dimension = *app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .and_then(|set| set.dimensions.values().next())
            .expect("the dimensional constraint created its dimension");
        assert!(
            !app.tabs[app.active_tab]
                .scene
                .dimension_is_annotational(dimension),
            "a new dimensional constraint starts in the dynamic form"
        );

        let record = |app: &mut OpenCADStudio| {
            request(app, json!({"op":"select","handles":[&lines[0]]}));
            let read = request(app, json!({"op":"get_selection"}));
            read["result"]["entities"][0]["constraints"].clone()
        };
        let dynamic = record(&mut app);
        assert_eq!(dynamic[0]["kind"], "Horizontal distance", "{dynamic}");
        assert_eq!(
            dynamic[0]["form"], "Dynamic",
            "the record names the form the dimension uses: {dynamic}"
        );

        let started = request(
            &mut app,
            json!({"op":"select","handles":[format!("{:X}", dimension.value())]}),
        );
        assert_eq!(started["ok"], true, "{started}");
        let started = request(&mut app, json!({"op":"run","cmd":"DCFORM"}));
        assert_eq!(started["status"], "waiting_input", "{started}");
        let converted = request(
            &mut app,
            json!({"op":"input","kind":"token","text":"Annotational"}),
        );
        assert_eq!(converted["ok"], true, "{converted}");
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "converting the selection finishes the command"
        );
        assert!(
            app.tabs[app.active_tab]
                .scene
                .dimension_is_annotational(dimension),
            "the selected constraint now uses the annotational form: {converted}"
        );
        // The conversion is one undo step; redo re-applies it.
        let undone = request(&mut app, json!({"op":"run","cmd":"UNDO"}));
        assert_eq!(undone["ok"], true, "{undone}");
        assert!(
            !app.tabs[app.active_tab]
                .scene
                .dimension_is_annotational(dimension),
            "UNDO restores the dynamic form: {undone}"
        );
        let redone = request(&mut app, json!({"op":"run","cmd":"REDO"}));
        assert_eq!(redone["ok"], true, "{redone}");
        assert!(
            app.tabs[app.active_tab]
                .scene
                .dimension_is_annotational(dimension),
            "REDO re-applies the annotational form: {redone}"
        );
        let annotational = record(&mut app);
        assert_eq!(annotational[0]["form"], "Annotational", "{annotational}");

        // Answering the same form again changes nothing and adds no history
        // step, so the UNDO that follows still reverts the real conversion.
        request(
            &mut app,
            json!({"op":"select","handles":[format!("{:X}", dimension.value())]}),
        );
        request(&mut app, json!({"op":"run","cmd":"DCFORM"}));
        let same = request(
            &mut app,
            json!({"op":"input","kind":"token","text":"Annotational"}),
        );
        assert_eq!(same["ok"], true, "{same}");
        let undone = request(&mut app, json!({"op":"run","cmd":"UNDO"}));
        assert!(
            !app.tabs[app.active_tab]
                .scene
                .dimension_is_annotational(dimension),
            "a repeated answer leaves no phantom undo step: {undone}"
        );
        request(&mut app, json!({"op":"run","cmd":"REDO"}));
        assert!(app.tabs[app.active_tab]
            .scene
            .dimension_is_annotational(dimension));

        // And back, so the conversion works both ways.
        request(
            &mut app,
            json!({"op":"select","handles":[format!("{:X}", dimension.value())]}),
        );
        request(&mut app, json!({"op":"run","cmd":"DCFORM"}));
        let converted = request(
            &mut app,
            json!({"op":"input","kind":"token","text":"Dynamic"}),
        );
        assert_eq!(converted["ok"], true, "{converted}");
        assert!(
            !app.tabs[app.active_tab]
                .scene
                .dimension_is_annotational(dimension),
            "the selected constraint is dynamic again: {converted}"
        );

        // A selection that carries no dimensional constraint is refused.
        request(&mut app, json!({"op":"select","handles":[&lines[1]]}));
        let started = request(&mut app, json!({"op":"run","cmd":"DCFORM"}));
        assert_eq!(started["status"], "waiting_input", "{started}");
        let refused = request(
            &mut app,
            json!({"op":"input","kind":"token","text":"Annotational"}),
        );
        assert_eq!(
            refused["ok"], false,
            "DCFORM must refuse a selection with no dimensional constraint: {refused}"
        );
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
    }

    /// A value other than the measured one is not just recorded: the same
    /// command that creates the constraint moves the geometry it drives.
    #[test]
    fn a_typed_constraint_value_moves_the_geometry_it_drives() {
        use crate::command::CmdResult;
        use crate::scene::parametric_constraints::{
            ConstraintKind, ParametricRef, ParametricScope,
        };

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 40,0"}));
        let lines = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .clone();
        let line = document::Handle::new(
            u64::from_str_radix(lines[0]["handle"].as_str().unwrap(), 16).unwrap(),
        );
        let task = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::ZERO,
            second_point: glam::DVec3::new(40.0, 0.0, 0.0),
            location: glam::DVec3::new(20.0, -10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: "d1".to_string(),
            expression: "100".to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();

        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(line_entity) = document.get_entity(line).unwrap() else {
            panic!("the picked entity is the line");
        };
        assert!(
            app.tabs[app.active_tab]
                .scene
                .parametric_constraint_set(ParametricScope::ModelSpace)
                .is_some_and(|set| !set.dimensions.is_empty()),
            "the constraint and its dimension were created"
        );
        assert!(
            line_entity.start.x.abs() < 1e-6,
            "the first point stays anchored: {}",
            line_entity.start.x
        );
        assert!(
            (line_entity.end.x - 100.0).abs() < 1e-6,
            "the typed 100 replaces the measured 40 across X: {}",
            line_entity.end.x
        );
        let dimension = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .and_then(|set| set.dimensions.values().next().copied())
            .expect("the constraint drives a dimension");
        let document::EntityType::Dimension(printed) = app.tabs[app.active_tab]
            .scene
            .session.document
            .get_entity(dimension)
            .unwrap()
        else {
            panic!("the constraint's dimension is a dimension");
        };
        assert_eq!(
            printed.base().user_text.as_deref(),
            Some("d1=100"),
            "the label carries the typed value, not the span that was drawn"
        );
    }

    /// A dynamic dimension is placed automatically: its label point is the
    /// zero sentinel and the dimension line's definition point holds where it
    /// was drawn. Both survive a save, so the label re-places the same way.
    #[test]
    fn a_dynamic_dimensions_placement_survives_a_save() {
        use crate::command::CmdResult;
        use crate::scene::parametric_constraints::{
            ConstraintKind, ParametricRef, ParametricScope,
        };

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 700,200 700,240"}));
        let drawn = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .clone();
        let line = document::Handle::new(
            u64::from_str_radix(drawn[0]["handle"].as_str().unwrap(), 16).unwrap(),
        );
        let task = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceY,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::new(700.0, 200.0, 0.0),
            second_point: glam::DVec3::new(700.0, 240.0, 0.0),
            location: glam::DVec3::new(740.0, 220.0, 0.0),
            axis: glam::DVec3::Y,
            direction: None,
            name: "d1".to_string(),
            expression: "40".to_string(),
            renamed: false,
            label: "Vertical distance constraint",
        }));
        app.drive_headless_task(task).unwrap();

        let dimension = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .and_then(|set| set.dimensions.values().next().copied())
            .expect("the constraint drives a dimension");
        let placement = |document: &document::Document| {
            let document::EntityType::Dimension(printed) = document
                .get_entity(dimension)
                .expect("the dimension is in the document")
            else {
                panic!("the constraint's dimension is a dimension");
            };
            (
                printed.base().definition_point,
                printed.base().text_middle_point,
                printed.base().text_user_positioned,
            )
        };
        let (definition, text, positioned) = placement(&app.tabs[app.active_tab].scene.session.document);
        assert!(
            (definition.x - 740.0).abs() < 1e-6,
            "the dimension line keeps the side the label was given on: {definition:?}"
        );
        assert!(
            text == document::types::Vector3::ZERO && !positioned,
            "a dynamic label is placed automatically, not pinned: {text:?}"
        );
        let bytes = document::DxfWriter::new(&app.tabs[app.active_tab].scene.session.document)
            .write_to_vec()
            .unwrap();
        let reopened = document::DxfReader::from_reader(std::io::Cursor::new(bytes))
            .unwrap()
            .read()
            .unwrap();
        let (saved_definition, saved_text, saved_positioned) = placement(&reopened);
        assert!(
            (saved_definition - definition).length() < 1e-6,
            "the dimension line holds its place through the save: {definition:?} -> {saved_definition:?}"
        );
        assert!(
            saved_text == text && saved_positioned == positioned,
            "the label is still auto-placed after the save"
        );
    }

    /// Editing the value afterwards drives the same geometry: the participant
    /// the constraint holds moves to the new value in the edit's own command.
    #[test]
    fn editing_a_constraint_value_moves_the_geometry_it_drives() {
        use crate::command::CmdResult;
        use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef};

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 40,0"}));
        let drawn = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .clone();
        let line = document::Handle::new(
            u64::from_str_radix(drawn[0]["handle"].as_str().unwrap(), 16).unwrap(),
        );
        let task = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::ZERO,
            second_point: glam::DVec3::new(40.0, 0.0, 0.0),
            location: glam::DVec3::new(20.0, -10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: "d1".to_string(),
            expression: "40".to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();
        let end_x = |app: &OpenCADStudio| {
            let document = &app.tabs[app.active_tab].scene.session.document;
            let document::EntityType::Line(line_entity) = document.get_entity(line).unwrap() else {
                panic!("the picked entity is the line");
            };
            line_entity.end.x
        };
        assert!(
            (end_x(&app) - 40.0).abs() < 1e-6,
            "the measured value leaves the line where it was drawn: {}",
            end_x(&app)
        );

        let edit = request(&mut app, json!({"op":"run","cmd":"DCVALUE d1 100"}));
        assert_eq!(edit["ok"], json!(true), "the value edit ran: {edit}");
        assert!(
            (end_x(&app) - 100.0).abs() < 1e-6,
            "DCVALUE to 100 moved the constrained line: {}",
            end_x(&app)
        );
    }

    /// Every type the umbrella offers resolves as a command of its own, so
    /// the option list is not the only way to reach any of them.
    #[test]
    fn every_umbrella_type_answers_to_its_own_command_name() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
        let umbrella = request(&mut app, json!({"op":"run","cmd":"GEOMCONSTRAINT"}));
        let prompt = umbrella["state"]["command"]["prompt"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let types: Vec<String> = prompt
            .match_indices('[')
            .next()
            .map(|(start, _)| {
                prompt[start + 1..]
                    .split(']')
                    .next()
                    .unwrap_or("")
                    .split('/')
                    .map(|token| token.trim().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert!(types.len() >= 12, "the umbrella lists its types: {prompt}");
        request(&mut app, json!({"op":"cancel"}));
        for token in &types {
            let name = format!("GC{}", token.to_uppercase());
            let opened = request(&mut app, json!({"op":"run","cmd": &name}));
            assert!(
                opened["ok"] == json!(true),
                "{name} does not reach the constraint it is named for: {opened}"
            );
            assert!(
                !app.command_line
                    .history_plain_text()
                    .contains(&format!("Unknown command: {name}")),
                "{name} is not a command"
            );
            request(&mut app, json!({"op":"cancel"}));
        }
    }

    /// The geometric umbrella's default follows the type used last, the way
    /// the dimensional umbrella's does, instead of a fixed `Coincident`.
    #[test]
    fn geom_constraint_remembers_the_last_type_used() {
        use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
        let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();
        request(&mut app, json!({"op":"select","handles":[&lines[0]]}));
        let applied = request(&mut app, json!({"op":"run","cmd":"GCHORIZONTAL"}));
        assert_eq!(applied["ok"], true, "{applied}");

        request(&mut app, json!({"op":"select","handles":[&lines[1]]}));
        let umbrella = request(&mut app, json!({"op":"run","cmd":"GEOMCONSTRAINT"}));
        assert_eq!(umbrella["status"], "waiting_input", "{umbrella}");
        let prompt = umbrella["state"]["command"]["prompt"]
            .as_str()
            .unwrap_or("")
            .to_string();
        assert!(
            prompt.contains("<Horizontal>"),
            "the umbrella remembers the type used last: {umbrella}"
        );

        // Enter takes that remembered type, not a fixed Coincident.
        let accepted = request(&mut app, json!({"op":"input","kind":"enter"}));
        assert_eq!(accepted["ok"], true, "{accepted}");
        let horizontal = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map(|set| {
                set.constraints
                    .iter()
                    .filter(|constraint| constraint.kind == ConstraintKind::Horizontal)
                    .count()
            })
            .unwrap_or(0);
        assert_eq!(
            horizontal, 2,
            "Enter applied the remembered type: {accepted}"
        );
    }

    /// The dedicated geometric-constraint names run the same handlers as the
    /// umbrella's tokens, so the two surfaces cannot drift.
    #[test]
    fn gc_named_constraints_run_the_umbrella_handlers() {
        use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};

        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 16,9"}));
        let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();

        request(
            &mut app,
            json!({"op":"select","handles":[&lines[0], &lines[1]]}),
        );
        let parallel = request(&mut app, json!({"op":"run","cmd":"GCPARALLEL"}));
        assert_eq!(parallel["ok"], true, "{parallel}");
        let parallel_count = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map(|set| {
                set.constraints
                    .iter()
                    .filter(|constraint| constraint.kind == ConstraintKind::Parallel)
                    .count()
            })
            .unwrap_or(0);
        assert_eq!(
            parallel_count, 1,
            "GCPARALLEL must add the parallel relation: {parallel}"
        );

        // A fresh drawing keeps the second pair clear of the first relation.
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 16,9"}));
        let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();
        request(
            &mut app,
            json!({"op":"select","handles":[&lines[0], &lines[1]]}),
        );
        let collinear = request(&mut app, json!({"op":"run","cmd":"GCCOLLINEAR"}));
        assert_eq!(collinear["ok"], true, "{collinear}");
        let collinear_count = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map(|set| {
                set.constraints
                    .iter()
                    .filter(|constraint| constraint.kind == ConstraintKind::Colinear)
                    .count()
            })
            .unwrap_or(0);
        assert_eq!(
            collinear_count, 1,
            "GCCOLLINEAR must add the collinear relation: {collinear}"
        );

        // With nothing selected the pick-driven names wait for their objects.
        request(&mut app, json!({"op":"select","handles":[]}));
        for cmd in ["GCTANGENT", "GCSYMMETRIC"] {
            let waiting = request(&mut app, json!({"op":"run","cmd":cmd}));
            assert_eq!(waiting["status"], "waiting_input", "{cmd}: {waiting}");
            request(&mut app, json!({"op":"cancel"}));
        }
    }

    #[test]
    fn command_discovery_explains_batch_and_interactive_use() {
        let mut app = OpenCADStudio::new_for_test();
        let detail = app
            .control_request(json!({"op":"commands","name":"pline"}))
            .0;
        assert_eq!(detail["command"]["name"], "PLINE");
        assert_eq!(
            detail["command"]["batch"]["examples"][0],
            "PLINE 0,0 10,0 10,10 C"
        );
        assert_eq!(detail["command"]["interactive"]["op"], "start");
        assert_eq!(detail["command"]["category"], "create");
        assert_eq!(detail["command"]["preconditions"]["document"], true);
        assert_eq!(
            app.control_request(json!({"op":"commands","name":"NOT_A_COMMAND"}))
                .0["code"],
            "unknown_command"
        );
    }
    #[test]
    fn control_queries_exact_curve_relationships_and_metrics() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE -5,0 5,0"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,-5 0,5"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 20,0 2"}));

        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        let first = lines["entities"][0]["handle"].as_str().unwrap();
        let second = lines["entities"][1]["handle"].as_str().unwrap();
        let intersections = app
            .control_request(json!({"op":"query","intersections":[first,second]}))
            .0;
        assert_eq!(intersections["count"], 1, "{intersections}");
        assert_eq!(
            intersections["intersections"][0]["point"],
            json!([0.0, 0.0])
        );

        // A sloping line crosses in plan, at a height of its own (#6402).
        request(&mut app, json!({"op":"run","cmd":"LINE -4,-4,0 4,4,16"}));
        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        let sloping = lines["entities"][2]["handle"].as_str().unwrap();
        let above = app
            .control_request(json!({"op":"query","intersections":[first,sloping]}))
            .0;
        assert_eq!(above["count"], 1, "{above}");
        assert_eq!(above["intersections"][0]["z_first"], 0.0, "{above}");
        assert_eq!(above["intersections"][0]["z_second"], 8.0, "{above}");

        // A 3D polyline on no plane has a length and no area.
        let i = app.active_tab;
        let corners = [[0.0, 0.0, 0.0], [3.0, 0.0, 4.0], [3.0, 12.0, 9.0]]
            .map(|[x, y, z]| document::types::Vector3::new(x, y, z));
        let handle = app.tabs[i].scene.add_entity(document::EntityType::Polyline3D(Box::new(
            document::entities::Polyline3D::from_points(corners.to_vec()),
        )));
        let measured = app
            .control_request(json!({"op":"measure","handles":[format!("{:X}", handle.value())]}))
            .0;
        let curve = &measured["measurements"][0]["curve"];
        assert_eq!(curve["length"], 18.0, "{measured}");
        assert_eq!(curve["area"], Value::Null, "{measured}");

        let nearest = app
            .control_request(json!({"op":"query","near":[20.0,0.0],"limit":1}))
            .0;
        assert_eq!(nearest["entities"][0]["type"], "Circle");
        assert_eq!(nearest["entities"][0]["distance"], 2.0);
        let circle = nearest["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();

        let contains = app
            .control_request(json!({"op":"query","contains_point":[20.0,0.0]}))
            .0;
        assert_eq!(contains["count"], 1, "{contains}");
        assert_eq!(contains["entities"][0]["handle"], circle);

        let projected = app
            .control_request(
                json!({"op":"query","handle":circle,"detail":"full","fields":["type"]}),
            )
            .0;
        assert_eq!(projected["entities"][0].as_object().unwrap().len(), 2);

        let measured = app
            .control_request(json!({"op":"measure","handles":[circle]}))
            .0;
        let curve = &measured["measurements"][0]["curve"];
        assert!((curve["length"].as_f64().unwrap() - std::f64::consts::TAU * 2.0).abs() < 1e-9);
        assert!((curve["area"].as_f64().unwrap() - std::f64::consts::PI * 4.0).abs() < 1e-9);
    }

    #[test]
    fn control_measure_solid_bounds_torus() {
        let mut app = OpenCADStudio::new_for_test();
        for center in [
            [0.0, 0.0, 0.0],
            [1000000000.25, -1000000000.5, 1000000000.75],
        ] {
            request(&mut app, json!({"op":"new"}));
            let created = request(
                &mut app,
                json!({"op":"run","cmd":format!("TORUS {},{},{} 10 3", center[0], center[1], center[2])}),
            );
            assert_eq!(created["status"], "completed", "{created}");
            let queried = request(&mut app, json!({"op":"query","type":"3DSOLID"}));
            let handle = queried["entities"][0]["handle"].clone();
            if center[0] != 0.0 {
                let key = document::Handle::new(
                    u64::from_str_radix(handle.as_str().unwrap(), 16).unwrap(),
                );
                let scene = &mut app.tabs[app.active_tab].scene;
                assert!(scene.models.meshes.contains_key(&key));
                // Keep the real mesh but force bounds to use its double-single vertices.
                let Some(document::EntityType::Solid3D(solid)) = scene.session.document.get_entity_mut(key)
                else {
                    panic!("expected a torus solid");
                };
                solid.acis_data = document::entities::AcisData::from_sat("");
            }
            let measured = request(&mut app, json!({"op":"measure","handles":[handle]}));
            let bounds = &measured["measurements"][0]["bounds"];
            for axis in 0..3 {
                let radius = if axis == 2 { 3.0 } else { 13.0 };
                let min = bounds["min"][axis].as_f64().unwrap();
                let max = bounds["max"][axis].as_f64().unwrap();
                assert!((min - (center[axis] - radius)).abs() < 0.1, "{measured}");
                assert!((max - (center[axis] + radius)).abs() < 0.1, "{measured}");
                assert!((max - min - 2.0 * radius).abs() < 0.2, "{measured}");
            }
        }
    }

    #[test]
    fn control_measure_solid_bounds_roundtrip() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let created = request(
            &mut app,
            json!({"op":"run","cmd":"BOX 20,30,40 26,35,40 4"}),
        );
        assert_eq!(created["status"], "completed", "{created}");
        let queried = request(&mut app, json!({"op":"query","type":"3DSOLID"}));
        let handle = queried["entities"][0]["handle"].clone();
        let path = std::env::temp_dir().join(format!("ocs-measure-bounds-{}.dwg", session_id()));
        for stage in 0..3 {
            let measured = request(&mut app, json!({"op":"measure","handles":[handle]}));
            let bounds = &measured["measurements"][0]["bounds"];
            for (field, expected) in [("min", [20.0, 30.0, 40.0]), ("max", [26.0, 35.0, 44.0])] {
                for axis in 0..3 {
                    assert!(
                        (bounds[field][axis].as_f64().unwrap() - expected[axis]).abs() < 1e-6,
                        "{measured}"
                    );
                }
            }
            if stage == 0 {
                assert_eq!(
                    request(&mut app, json!({"op":"save","path":path}))["ok"],
                    true
                );
                request(&mut app, json!({"op":"new"}));
                assert_eq!(
                    request(&mut app, json!({"op":"open","path":path}))["status"],
                    "completed"
                );
            } else if stage == 1 {
                app.tabs[app.active_tab].scene.models.meshes.clear();
                app.tabs[app.active_tab].scene.models.block_meshes.clear();
            }
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn control_measure_solid_bounds_preserves_curve_bounds() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        for (cmd, kind, min, max, length) in [
            (
                "LINE -5,0 5,0",
                "Line",
                [-5.0, 0.0, 0.0],
                [5.0, 0.0, 0.0],
                10.0,
            ),
            (
                "CIRCLE 20,0 2",
                "Circle",
                [18.0, -2.0, 0.0],
                [22.0, 2.0, 0.0],
                std::f64::consts::TAU * 2.0,
            ),
        ] {
            assert_eq!(
                request(&mut app, json!({"op":"run","cmd":cmd}))["status"],
                "completed"
            );
            let queried = request(&mut app, json!({"op":"query","type":kind}));
            let measured = request(
                &mut app,
                json!({"op":"measure","handles":[queried["entities"][0]["handle"]]}),
            );
            let measurement = &measured["measurements"][0];
            assert_eq!(measurement["bounds"], json!({"min":min,"max":max}));
            assert!((measurement["curve"]["length"].as_f64().unwrap() - length).abs() < 1e-9);
            assert_eq!(measurement["curve"]["bounded"], true);
            assert_eq!(measurement["curve"]["closed"], kind == "Circle");
            if kind == "Circle" {
                assert!(
                    (measurement["curve"]["area"].as_f64().unwrap() - std::f64::consts::PI * 4.0)
                        .abs()
                        < 1e-9
                );
            } else {
                assert!(measurement["curve"]["area"].is_null());
            }
        }
        for handles in [json!([]), json!(["FFFFFFFFFFFFFFFF"])] {
            let measured = request(&mut app, json!({"op":"measure","handles":handles}));
            assert_eq!(measured["ok"], true);
            assert_eq!(measured["measurements"], json!([]));
        }
    }

    #[test]
    fn control_measure_solid_bounds_without_geometry() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let scene = &mut app.tabs[app.active_tab].scene;
        let handle = scene
            .session.document
            .add_entity(document::EntityType::Solid3D(
                Box::new(document::entities::Solid3D::new()),
            ))
            .unwrap();
        let entity = scene.session.document.get_entity(handle).unwrap();
        let (min, max) = crate::scene::convert::tess::entity_bounds_in(&scene.session.document, entity);
        let measured = request(
            &mut app,
            json!({"op":"measure","handles":[format!("{:X}", handle.value())]}),
        );
        let measurement = &measured["measurements"][0];
        assert_eq!(measurement["bounds"], json!({"min":min,"max":max}));
        for field in ["min", "max"] {
            for axis in 0..3 {
                assert!(measurement["bounds"][field][axis]
                    .as_f64()
                    .unwrap()
                    .is_finite());
            }
        }
        assert!(measurement["mesh"].is_null());
    }

    #[test]
    fn control_shell_roundtrips_with_kernel_mass_properties() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"start","cmd":"BOX"}));
        request(
            &mut app,
            json!({"op":"input","kind":"point","point":[0.0,0.0,0.0]}),
        );
        request(
            &mut app,
            json!({"op":"input","kind":"point","point":[6.0,5.0,0.0]}),
        );
        assert_eq!(
            request(&mut app, json!({"op":"input","kind":"token","text":"4"}))["status"],
            "completed"
        );
        let handle = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .find_map(|entity| {
                matches!(entity, document::EntityType::Solid3D(_)).then(|| entity.common().handle)
            })
            .unwrap();
        let handle_text = format!("{:X}", handle.value());

        request(&mut app, json!({"op":"select","handles":[handle_text]}));
        request(&mut app, json!({"op":"start","cmd":"SHELL"}));
        request(
            &mut app,
            json!({"op":"input","kind":"entity","handle":handle_text,"point":[3.0,2.5,4.0]}),
        );
        request(&mut app, json!({"op":"input","kind":"enter"}));
        assert_eq!(
            request(&mut app, json!({"op":"input","kind":"token","text":"0.5"}))["status"],
            "completed"
        );

        let measured = app.control_measure(&json!({"handles":[handle_text]}));
        let mesh = &measured["measurements"][0]["mesh"];
        assert!(
            (mesh["volume"].as_f64().unwrap() - 50.0).abs() < 1e-9,
            "{}",
            mesh["volume"]
        );
        assert_eq!(mesh["principal_moments"].as_array().unwrap().len(), 3);
        assert!(matches!(
            app.tabs[app.active_tab]
                .scene
                .session.document
                .solid_history_operation(handle),
            Some(document::objects::SolidHistoryOperation::Brep(_))
        ));

        assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
        let restored = app.control_measure(&json!({"handles":[handle_text]}));
        assert!(
            (restored["measurements"][0]["mesh"]["volume"]
                .as_f64()
                .unwrap()
                - 120.0)
                .abs()
                < 1e-9
        );
        assert_eq!(request(&mut app, json!({"op":"redo"}))["ok"], true);

        let path = std::env::temp_dir().join(format!("ocs-shell-{}.dwg", session_id()));
        assert_eq!(
            request(&mut app, json!({"op":"save","path":path}))["ok"],
            true
        );
        request(&mut app, json!({"op":"new"}));
        assert_eq!(
            request(&mut app, json!({"op":"open","path":path}))["status"],
            "completed"
        );
        let reopened = app.control_measure(&json!({"handles":[handle_text]}));
        assert!(
            (reopened["measurements"][0]["mesh"]["volume"]
                .as_f64()
                .unwrap()
                - 50.0)
                .abs()
                < 1e-9
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn control_retry_is_idempotent_and_stale_state_rejected() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let state = app.control_state();
        let req = json!({"op":"run","cmd":"LINE 0,0 10,0","request_id":"line","document_id":state["document_id"],"revision":state["revision"]});
        let (first, t) = app.control_request(req.clone());
        app.drive_headless_task(t).unwrap();
        let repeat = app.control_request(req.clone()).0;
        assert!(repeat["ok"] == true, "{first} {repeat}");
        assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 1);
        let mut stale = req;
        stale["request_id"] = json!("stale");
        assert_eq!(app.control_request(stale).0["code"], "stale_state");
    }
    #[test]
    fn external_change_modal_actions_are_automatable() {
        let mut app = OpenCADStudio::new_for_test();
        let names = super::actions::NAMES;
        for name in [
            "external_change_reload",
            "external_change_overwrite",
            "external_change_save_as",
            "external_change_cancel",
        ] {
            assert!(names.contains(&name), "{name} should be listed");
        }
        // No conflict pending: the action is a harmless no-op, not an error.
        let reply = request(
            &mut app,
            json!({
                "op":"action",
                "request_id":"external-action-noop",
                "name":"external_change_reload"
            }),
        );
        assert_eq!(reply["status"], "completed", "{reply}");
    }

    fn recoverable_open_failure(app: &mut OpenCADStudio) {
        app.file_jobs.opening = Some(crate::app::OpenProgress {
            id: 7,
            name: "damaged.dwg".to_string(),
            source_path: None,
            size_bytes: 0,
            state: std::sync::Arc::new(crate::io::OpenProgressState::new(
                crate::app::OPEN_PHASE_READING,
            )),
            started: std::time::Instant::now(),
            recovery_error: None,
            recovery_read_stats: None,
            fingerprint: None,
        });
        let _ = app.update(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileOpened(
            7,
            Err(crate::io::OpenLoadError {
                message: "Invalid record at handle 0x5B87, type_code=37".to_string(),
                source_sha256: None,
                read_stats: None,
                recovery_available: true,
            }),
        )));
    }

    /// A request that fails after it returned settles with that failure
    /// (its `code` and `error`) and its `request_id`, as if it had failed
    /// at once.
    #[test]
    fn a_later_failure_settles_with_its_code_and_request_id() {
        let mut app = OpenCADStudio::new_for_test();
        app.control.pending = Some(Operation {
            id: "later-failure".to_string(),
            request: json!({"op":"dgn_import"}),
            pending: 0,
            error_revision: app.command_line.error_revision,
            document_id: None,
            origin_document: app.tabs[app.active_tab].id,
            document_epoch: 0,
            undo_depth: 0,
            result: json!({}),
            cancelled: false,
            failure: None,
        });
        app.set_control_failure(failure("invalid_dgn", "Not a DGN file"));
        app.control_settle();
        let (_, _, response) = app.control.completed.back().expect("settled").clone();
        assert_eq!(
            response,
            json!({"ok":false,"status":"failed","code":"invalid_dgn","error":"Not a DGN file","request_id":"later-failure"})
        );
    }

    #[test]
    fn controlled_open_recovers_instead_of_waiting_on_the_recovery_prompt() {
        let mut app = OpenCADStudio::new_for_test();
        let errors = app.command_line.error_revision;
        app.control.pending = Some(Operation {
            id: "open-damaged".to_string(),
            request: json!({"op":"open","path":"damaged.dwg"}),
            pending: 0,
            error_revision: errors,
            document_id: None,
            origin_document: app.tabs[app.active_tab].id,
            document_epoch: 0,
            undo_depth: 0,
            result: json!({}),
            cancelled: false,
            failure: None,
        });
        recoverable_open_failure(&mut app);
        assert!(app.file_jobs.opening.is_none());
        assert_ne!(
            app.active_modal,
            Some(crate::app::ModalKind::RecoveryPrompt)
        );
        app.control_settle();
        let reply = app
            .control_request(json!({"op":"operation","request_id":"open-damaged"}))
            .0;
        assert_eq!(reply["status"], "failed", "{reply}");
        assert!(app.control.pending.is_none());
    }

    #[test]
    fn recovery_prompt_is_answerable_through_actions() {
        let mut app = OpenCADStudio::new_for_test();
        assert!(super::actions::NAMES.contains(&"recovery_accept"));
        let reply = request(
            &mut app,
            json!({"op":"action","request_id":"accept-none","name":"recovery_accept"}),
        );
        assert_eq!(reply["status"], "completed", "{reply}");

        recoverable_open_failure(&mut app);
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::RecoveryPrompt)
        );
        let reply = request(
            &mut app,
            json!({"op":"action","request_id":"decline","name":"close_modal"}),
        );
        assert_eq!(reply["status"], "completed", "{reply}");
        assert!(app.file_jobs.opening.is_none());
        assert_ne!(
            app.active_modal,
            Some(crate::app::ModalKind::RecoveryPrompt)
        );
    }

    #[test]
    fn close_confirmation_prompt_is_automatable() {
        use crate::app::ModalKind;
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(
            request(&mut app, json!({"op":"new"}))["status"],
            "completed"
        );
        assert_eq!(
            request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}))["status"],
            "completed"
        );
        let names = super::actions::NAMES;
        for name in ["dialog_ok", "dialog_discard", "dialog_cancel"] {
            assert!(names.contains(&name), "{name} should be listed");
        }
        // Cancel dismisses the prompt and leaves the drawing open.
        let closed = request(&mut app, json!({"op":"action","name":"close_document"}));
        assert_eq!(closed["status"], "waiting_input", "{closed}");
        assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
        let cancelled = request(&mut app, json!({"op":"action","name":"dialog_cancel"}));
        assert_eq!(cancelled["ok"], true, "{cancelled}");
        assert_ne!(app.active_modal, Some(ModalKind::Unsaved));
        assert_eq!(request(&mut app, json!({"op":"entities"}))["total"], 1);
        // Discard closes the drawing without saving it.
        let closed = request(&mut app, json!({"op":"action","name":"close_document"}));
        assert_eq!(closed["status"], "waiting_input", "{closed}");
        assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
        let discarded = request(&mut app, json!({"op":"action","name":"dialog_discard"}));
        assert_eq!(discarded["ok"], true, "{discarded}");
        assert_ne!(app.active_modal, Some(ModalKind::Unsaved));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(request(&mut app, json!({"op":"entities"}))["total"], 0);
        // Save closes the drawing through the save flow rather than refusing.
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(
            request(&mut app, json!({"op":"new"}))["status"],
            "completed"
        );
        let path = std::env::temp_dir().join(format!("ocs-close-{}.dwg", session_id()));
        assert_eq!(
            request(&mut app, json!({"op":"save","path":path}))["ok"],
            true
        );
        let drawn = request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        assert_eq!(drawn["ok"], true, "{drawn}");
        let closed = request(&mut app, json!({"op":"action","name":"close_document"}));
        assert_eq!(closed["status"], "waiting_input", "{closed}");
        assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
        let saved = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
        assert_ne!(saved["code"], "no_dialog", "{saved}");
        assert_ne!(app.active_modal, Some(ModalKind::Unsaved));
        assert!(path.is_file(), "the closed drawing was written to disk");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn block_edit_changes_dialog_is_answerable_through_the_automation_bridge() {
        use crate::app::ModalKind;
        use document::entities::{Insert, Line};
        use document::types::Vector3;
        use document::EntityType;

        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "EDIT_ME",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_X,
            ))],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("EDIT_ME", Vector3::ZERO))))
            .unwrap();
        app.tabs[i].dirty = false;

        let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
        assert!(app.tabs[i].active_block_edit.is_some());
        let drawn = request(&mut app, json!({"op":"run","cmd":"LINE 0,0 5,0"}));
        assert_eq!(drawn["ok"], true, "{drawn}");

        let _ = app.dispatch_command("BCLOSE");
        assert_eq!(app.active_modal, Some(ModalKind::BlockEditChanges));
        let cancelled = request(&mut app, json!({"op":"action","name":"dialog_cancel"}));
        assert_eq!(cancelled["ok"], true, "{cancelled}");
        assert!(app.tabs[i].active_block_edit.is_some());

        let _ = app.dispatch_command("BCLOSE");
        assert_eq!(app.active_modal, Some(ModalKind::BlockEditChanges));
        let discarded = request(&mut app, json!({"op":"action","name":"dialog_discard"}));
        assert_eq!(discarded["ok"], true, "{discarded}");
        assert!(app.tabs[i].active_block_edit.is_none());

        let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
        assert!(app.tabs[i].active_block_edit.is_some());
        let drawn = request(&mut app, json!({"op":"run","cmd":"LINE 5,0 10,0"}));
        assert_eq!(drawn["ok"], true, "{drawn}");

        let _ = app.dispatch_command("BCLOSE");
        assert_eq!(app.active_modal, Some(ModalKind::BlockEditChanges));
        let saved = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
        assert_ne!(saved["code"], "no_dialog", "{saved}");
        assert!(app.tabs[i].active_block_edit.is_none());
    }

    #[test]
    fn write_block_dialog_is_answerable_through_the_automation_bridge() {
        use crate::app::ModalKind;
        use document::entities::Line;
        use document::types::Vector3;
        use document::EntityType;

        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_X,
            )))
            .unwrap();

        let temp = std::env::temp_dir().join(format!("ocs-wblock-{}.dwg", session_id()));
        let _ = std::fs::remove_file(&temp);
        let drawn = request(&mut app, json!({"op":"run","cmd":"SELECTALL"}));
        assert_eq!(drawn["ok"], true, "{drawn}");
        let opened = request(&mut app, json!({"op":"run","cmd":"WBLOCK"}));
        assert_ne!(opened["code"], "bad_request", "{opened}");
        assert_eq!(app.active_modal, Some(ModalKind::WriteBlock));
        for value in [
            "source=objects",
            "object_mode=delete",
            &format!("file={}", temp.to_string_lossy()),
            "unit=6",
        ] {
            let reply = request(
                &mut app,
                json!({"op":"action","name":"wblock_dialog","value":value}),
            );
            assert_eq!(reply["ok"], true, "{value}: {reply}");
        }
        let applied = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
        assert_ne!(applied["code"], "no_dialog", "{applied}");
        assert!(temp.is_file(), "WBLOCK wrote {}", temp.display());
        let _ = std::fs::remove_file(&temp);
        assert_ne!(app.active_modal, Some(ModalKind::WriteBlock));
    }

    #[test]
    fn block_definition_dialog_fields_are_automatable() {
        use crate::app::ModalKind;
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(
            request(&mut app, json!({"op":"new"}))["status"],
            "completed"
        );
        let drawn = request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        assert_eq!(drawn["ok"], true, "{drawn}");
        let selected = request(&mut app, json!({"op":"run","cmd":"SELECTALL"}));
        assert_eq!(selected["ok"], true, "{selected}");
        let opened = request(&mut app, json!({"op":"run","cmd":"BLOCK"}));
        assert_ne!(opened["code"], "bad_request", "{opened}");
        assert_eq!(app.active_modal, Some(ModalKind::BlockDefinition));
        for value in [
            "name=ROBOT_BA_5",
            "base_on_screen=1",
            "base_x=2.5",
            "base_y=7.125",
            "base_z=0.5",
            "mode=convert",
            "annotative=1",
            "scale_uniformly=1",
            "allow_exploding=0",
            "match_orientation=1",
            "unit=4",
            "description=A welded part",
        ] {
            let reply = request(
                &mut app,
                json!({"op":"action","name":"block_def_dialog","value":value}),
            );
            assert_eq!(reply["ok"], true, "{value}: {reply}");
        }
        let applied = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
        assert_ne!(applied["code"], "no_dialog", "{applied}");
        assert_ne!(app.active_modal, Some(ModalKind::BlockDefinition));
        let record = app.tabs[app.active_tab]
            .scene
            .session.document
            .block_records
            .get("ROBOT_BA_5")
            .cloned();
        let record = record.expect("the definition was created through the bridge");
        assert_eq!(record.units, 4, "the unit was applied");
        // The definition's own base point stays ZERO by contract; the picked
        // base becomes the position of the convert-mode reference.
        let placed_base = app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Insert(ins) if ins.block_name == "ROBOT_BA_5" => {
                    Some(ins.insert_point)
                }
                _ => None,
            })
            .expect("convert mode placed a reference of the new definition");
        assert!(
            (placed_base.x - 2.5).abs() < 1e-9
                && (placed_base.y - 7.125).abs() < 1e-9
                && (placed_base.z - 0.5).abs() < 1e-9,
            "the typed base point was applied: {placed_base:?}"
        );
        assert_eq!(record.explodable, false, "allow_exploding=0 was applied");
        assert_eq!(record.scale_uniformly, true, "scale_uniformly was applied");
        assert!(
            record.description.contains("welded part"),
            "description was applied: {}",
            record.description
        );
    }

    #[test]
    fn pending_request_id_reuse_rejects_changed_payload() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        assert_eq!(
            request(&mut app, json!({"op":"new"}))["status"],
            "completed"
        );

        let pending = request(
            &mut app,
            json!({
                "op":"user_select",
                "request_id":"pending-reuse",
                "prompt":"pick the first object"
            }),
        );
        assert_eq!(pending["status"], "running", "{pending}");

        let changed = request(
            &mut app,
            json!({
                "op":"user_select",
                "request_id":"pending-reuse",
                "prompt":"pick a different object"
            }),
        );
        assert_eq!(changed["code"], "request_id_reused", "{changed}");
        assert!(
            changed["error"].as_str().unwrap().contains("pending-reuse"),
            "{changed}"
        );

        let cancelled = request(
            &mut app,
            json!({"op":"cancel","request_id":"cancel-pending-reuse"}),
        );
        assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
    }

    #[test]
    fn control_errors_and_missing_entities_do_not_report_success() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let result = request(&mut app, json!({"op":"run","cmd":"NONEXISTENT_COMMAND"}));
        assert_eq!(result["status"], "failed", "{result}");
        assert_eq!(
            request(&mut app, json!({"op":"select","handles":["FFFFFFFF"]}))["code"],
            "entity_absent"
        );
        assert_eq!(
            app.automation_op(r#"{"op":"run","cmd":"NONEXISTENT_COMMAND"}"#)["ok"],
            false
        );
    }
    #[test]
    fn cancel_ends_the_started_command() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let started = request(&mut app, json!({"op":"start","cmd":"PURGE"}));
        assert_eq!(started["status"], "waiting_input", "{started}");
        // A dialog left open by the load (missing fonts) takes the first Esc.
        app.active_modal = Some(crate::app::ModalKind::MissingFonts);
        let cancelled = request(&mut app, json!({"op":"cancel"}));
        assert_eq!(cancelled["state"]["command"], Value::Null, "{cancelled}");
        let next = request(&mut app, json!({"op":"start","cmd":"LINE"}));
        assert_eq!(next["status"], "waiting_input", "{next}");
    }
    #[test]
    fn cancel_of_another_clients_command_needs_force() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let id = app.control_state()["document_id"].clone();
        let send = |app: &mut OpenCADStudio, extra: Value| {
            let mut req = json!({
                "protocol":1,
                "request_id":format!("force-{}", app.control.serial),
                "document_id":id.clone(),
            });
            req.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let (reply, task) = app.control_request(req);
            app.drive_headless_task(task).unwrap();
            reply
        };
        send(&mut app, json!({"op":"start","cmd":"LINE","client_id":"a"}));
        assert_eq!(app.control_state()["command_owner_client_id"], "a");
        let refused = send(&mut app, json!({"op":"cancel","client_id":"b"}));
        assert_eq!(refused["code"], "command_busy");
        assert_eq!(refused["owner_client_id"], "a");
        assert!(!app.control_state()["command"].is_null());
        let forced = send(
            &mut app,
            json!({"op":"cancel","client_id":"b","force":true}),
        );
        assert_ne!(forced["code"], "command_busy");
        assert!(app.control_state()["command"].is_null());
    }

    /// A client clicks and drags in the previews of a dialog that take it, and
    /// the plugin answers with another picture (API v114).
    #[test]
    fn a_preview_is_clicked_and_dragged_by_a_client() {
        use crate::command::{CadCommand, CmdResult, DialogCommand};
        use ocs_plugin_api::dialog::{
            DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue, PointerUse,
            SketchItem,
        };
        type Events = std::sync::Arc<std::sync::Mutex<Vec<DialogEvent>>>;
        struct Own(Events);
        impl CadCommand for Own {
            fn name(&self) -> &'static str {
                "PREVIEWTEST"
            }
            fn prompt(&self) -> String {
                "Preview".into()
            }
            fn on_point(&mut self, _: glam::DVec3) -> CmdResult {
                CmdResult::Cancel
            }
            fn on_enter(&mut self) -> CmdResult {
                CmdResult::Cancel
            }
            fn dialog_command(&self) -> Option<&dyn DialogCommand> {
                Some(self)
            }
            fn dialog_command_mut(&mut self) -> Option<&mut dyn DialogCommand> {
                Some(self)
            }
        }
        impl DialogCommand for Own {
            fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
                let id = event.control_id.clone();
                self.0.lock().unwrap().push(event);
                DialogActionResponse::UpdateValues([(id, DialogValue::Sketch(vec![mark()]))].into())
            }
        }
        fn mark() -> SketchItem {
            SketchItem::Line {
                from: [0.0; 2],
                to: [9.0; 2],
                color: None,
            }
        }
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let events = Events::default();
        let i = app.active_tab;
        app.tabs[i].active_cmd = Some(Box::new(Own(events.clone())));
        app.control.owner = Some((app.tabs[i].id, "test".into()));
        let ids = ["none", "click", "drag", "live", "off", "hidden"];
        let def = ids.into_iter().fold(DialogDef::new("Preview"), |def, id| {
            let items = Vec::new();
            def.with_control(DialogControl::Sketch {
                id: id.into(),
                width: 90.0,
                height: 90.0,
                items,
            })
        });
        app.open_plugin_dialog(
            def.pointer("click", PointerUse::Click)
                .pointer("drag", PointerUse::Drag)
                .pointer("live", PointerUse::Live)
                .pointer("off", PointerUse::Live)
                .pointer("hidden", PointerUse::Live)
                .hidden("hidden")
                .disabled("off"),
        );
        let mut act = |value: &str| {
            let reply = request(
                &mut app,
                json!({"op":"action","name":"plugin_dialog","value":value}),
            );
            let heard: Vec<_> = std::mem::take(&mut *events.lock().unwrap())
                .into_iter()
                .map(|event| (event.control_id, event.action, event.value))
                .collect();
            (reply, heard)
        };
        let told = |id: &str, action: &str, points: &[[f32; 2]]| {
            let points = Some(DialogValue::PreviewPoints(points.to_vec()));
            (id.to_owned(), action.to_owned(), points)
        };
        for id in ["click", "drag", "live"] {
            let (reply, heard) = act(&format!("{id}=10,20.5"));
            assert_eq!(reply["ok"], true, "{reply}");
            assert_eq!(heard, [told(id, "click", &[[10.0, 20.5]])]);
        }
        let points = [[10.0, 20.0], [-5.0, 40.0]];
        assert_eq!(act("drag=10,20>-5,40").1, [told("drag", "drop", &points)]);
        let both = [told("live", "drag", &points), told("live", "drop", &points)];
        assert_eq!(act("live=10,20>-5,40").1, both);
        for wrong in [
            "none=1,1",
            "off=1,1",
            "hidden=1,1",
            "click=1,1>2,2",
            "live=a,b",
            "live=1",
            "live=1,nan",
            "live=1,1>2",
        ] {
            let (reply, heard) = act(wrong);
            assert_eq!(reply["code"], "invalid_value", "{wrong}: {reply}");
            assert!(heard.is_empty(), "{wrong}");
        }
        // An event that waited while the plugin opened another window.
        let late = |id: &str| {
            use crate::ui::window::plugin_dialog::PluginDialogMsg as D;
            let points = Some(DialogValue::PreviewPoints(points.to_vec()));
            Message::PluginDialog(D::ControlEvent(id.into(), "drop".into(), points))
        };
        let _ = app.update(late("gone"));
        assert!(events.lock().unwrap().is_empty());
        let _ = app.update(late("live"));
        assert_eq!(events.lock().unwrap().len(), 1);
        let dialog = app.plugins.plugin_dialog_state.as_ref().expect("open");
        assert_eq!(dialog.sketches.get("live"), Some(&vec![mark()]));
        assert_eq!(dialog.sketches.get("none"), None);
    }

    /// #3450 B2: the bridge reads and fills an open plugin dialog and
    /// confirms it. A6: a plugin greys a ribbon button out and shows status
    /// text.
    #[test]
    fn plugin_dialog_is_driven_and_the_plugin_sets_ribbon_and_status() {
        use ocs_plugin_api::dialog::{DialogControl, DialogDef};
        use ocs_plugin_api::host::HostApi;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.open_plugin_dialog(
            DialogDef::new("Route")
                .with_control(DialogControl::Text {
                    id: "name".into(),
                    label: "Name".into(),
                    default: String::new(),
                })
                .with_control(DialogControl::Checkbox {
                    id: "lit".into(),
                    label: "Lit".into(),
                    default: false,
                })
                .with_control(DialogControl::Choice {
                    id: "kind".into(),
                    label: "Kind".into(),
                    options: vec!["Cable".into(), "Duct".into()],
                    default_index: 0,
                }),
        );
        let action = |app: &mut OpenCADStudio, value: &str| {
            request(app, json!({"op":"action","name":"plugin_dialog","value":value}))
        };
        for value in ["name=K-12", "lit=1", "kind=Duct"] {
            let reply = action(&mut app, value);
            assert_eq!(reply["ok"], true, "{value}: {reply}");
        }
        assert_eq!(action(&mut app, "nosuch=1")["code"], "no_control");
        assert_eq!(action(&mut app, "kind=Pole")["code"], "invalid_value");
        let dialog = app.control_state()["plugin_dialog"].clone();
        assert_eq!(dialog["title"], "Route");
        assert_eq!(dialog["values"]["name"], json!({"Text":"K-12"}));
        assert_eq!(dialog["values"]["lit"], json!({"Bool":true}));
        assert_eq!(dialog["values"]["kind"]["Choice"]["text"], "Duct");
        assert_eq!(action(&mut app, "submit")["ok"], true);
        assert!(app.plugins.plugin_dialog_state.is_none());
        assert_eq!(action(&mut app, "submit")["code"], "no_dialog");

        let tab = app.active_tab;
        let mut host = crate::plugin::host::HostSession::new(&mut app, tab);
        assert!(!host.set_ribbon_enabled("NO_SUCH_TOOL", false));
        assert!(host.set_ribbon_enabled("LINE", false));
        assert!(host.set_status_text("acme/terrain", Some("Terrain: none")));
        drop(host);
        let _ = request(&mut app, json!({"op":"action","name":"ribbon_press","value":"draw/LINE"}));
        assert!(app.tabs[tab].active_cmd.is_none(), "a greyed tool does not start");
        assert_eq!(app.tabs[tab].plugin_status["acme/terrain"], "Terrain: none");
        // Another drawing has its own ribbon and status state.
        request(&mut app, json!({"op":"new"}));
        assert_ne!(app.active_tab, tab);
        assert!(app.tabs[app.active_tab].plugin_disabled_tools.is_empty());
        assert!(app.tabs[app.active_tab].plugin_status.is_empty());
        app.active_tab = tab;
        let mut host = crate::plugin::host::HostSession::new(&mut app, tab);
        assert!(host.set_ribbon_enabled("LINE", true));
        assert!(host.set_status_text("acme/terrain", None));
        drop(host);
        assert!(app.tabs[tab].plugin_disabled_tools.is_empty());
        assert!(app.tabs[tab].plugin_status.is_empty());
    }

    /// API v92: a list row of a panel is clicked, opened, ticked and its button
    /// pressed over the bridge, each reaching the plugin as its own action.
    #[test]
    fn a_plugin_list_row_is_driven() {
        use ocs_plugin_api::dialog::{DialogControl, ListTreeRow, PanelDef, RowMark, TextStyle};
        use ocs_plugin_api::host::HostApi;
        let mut app = OpenCADStudio::new_for_test();
        let row = |id: &str, mark, button: Option<String>| DialogControl::ListRow {
            id: id.into(),
            title: id.into(),
            detail: None,
            detail_style: TextStyle::Normal,
            mark,
            note: None,
            tree: ListTreeRow { depth: 0, expanded: button.is_some().then_some(false) },
            button,
            icon: None,
            heads_group: false,
        };
        let panel = PanelDef::new("map", "Map")
            .with_control(row("roads", Some(RowMark::Eye(false)), Some("Add".into())))
            .with_control(row("plain", None, None));
        assert!(crate::plugin::host::HostSession::new(&mut app, 0).register_panel(panel));
        let mut act = |id: &str, action: &str, value: Value| {
            crate::plugin::v4_support::take_test_dispatch_log();
            let reply = request(
                &mut app,
                json!({"op":"panel_action","panel_id":"map","control_id":id,"action":action,"value":value}),
            );
            let mark = app.plugin_panels["map"].bool_values.get("roads").copied();
            // The first request also tells the plugins about the drawing.
            let mut heard = crate::plugin::v4_support::take_test_dispatch_log();
            heard.retain(|notification| notification.starts_with("PanelAction"));
            (reply["ok"] == true, heard, mark)
        };
        let heard = |action: &str| vec![format!("PanelAction(map.roads, {action})")];
        assert_eq!(act("roads", "click", Value::Null), (true, heard("click"), Some(false)));
        assert_eq!(act("roads", "toggle", Value::Null), (true, heard("toggle"), Some(false)));
        assert_eq!(act("roads", "button", Value::Null), (true, heard("button"), Some(false)));
        assert_eq!(act("roads", "change", json!(true)), (true, heard("change"), Some(true)));
        assert!(!act("plain", "change", json!(true)).0);
        assert!(!act("plain", "toggle", Value::Null).0);
        assert!(!act("plain", "button", Value::Null).0);
    }

    /// API v115: a client of the bridge cannot use a control that is kept for
    /// the person at the screen, by whatever way; that person can.
    #[test]
    fn a_client_cannot_use_what_is_kept_for_the_person() {
        use crate::ui::window::plugin_dialog::PluginDialogMsg as D;
        use crate::ui::window::plugin_panel::PluginPanelMsg as P;
        use ocs_plugin_api::dialog::{DialogControl, DialogDef, PanelDef, CONFIRM_ID};
        use ocs_plugin_api::host::HostApi;
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let button = |id: &str, action: Option<&str>| DialogControl::Button {
            id: id.into(),
            label: id.into(),
            action: action.map(Into::into),
            align_h: None,
            width: None,
        };
        let always = DialogControl::Checkbox { id: "always".into(), label: "Always".into(), default: false };
        let heard = || {
            let mut log = crate::plugin::v4_support::take_test_dispatch_log();
            log.retain(|notification| notification.starts_with("PanelAction"));
            log
        };

        let panel = PanelDef::new("sources", "Sources")
            .with_control(button("allow", None))
            .with_control(button("line", Some("LINE")))
            .with_control(button("deny", None))
            .with_control(always.clone())
            .with_person_only("allow")
            .with_person_only("line")
            .with_person_only("always");
        assert!(crate::plugin::host::HostSession::new(&mut app, 0).register_panel(panel));
        assert_eq!(app.control_state()["plugin_panels"][0]["person_only"], json!(["allow", "line", "always"]));
        heard();
        for (op, id, value) in [
            ("panel_action", "allow", Value::Null),
            ("panel_button", "line", Value::Null),
            ("panel_action", "always", json!(true)),
        ] {
            let action = if value.is_null() { "click" } else { "change" };
            let reply = request(
                &mut app,
                json!({"op":op,"panel_id":"sources","control_id":id,"action":action,"value":value}),
            );
            assert_eq!((&reply["ok"], &reply["code"]), (&json!(false), &json!("person_only")), "{id}: {reply}");
        }
        assert!(heard().is_empty());
        assert!(!app.plugin_panels["sources"].bool_values["always"]);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let reply = request(&mut app, json!({"op":"panel_action","panel_id":"sources","control_id":"deny"}));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(heard(), ["PanelAction(sources.deny, click)"]);
        let _ = app.update(Message::PluginPanel(P::ButtonClick("sources".into(), "allow".into(), None)));
        assert_eq!(heard(), ["PanelAction(sources.allow, click)"]);

        let open = |app: &mut OpenCADStudio| {
            app.open_plugin_dialog(
                DialogDef::new("Permission")
                    .with_control(button("allow", None))
                    .with_control(always.clone())
                    .person_only("allow")
                    .person_only("always")
                    .person_only(CONFIRM_ID),
            )
        };
        open(&mut app);
        assert_eq!(app.control_state()["plugin_dialog"]["person_only"], json!(["allow", "always", "accept"]));
        for asked in ["button=allow", "always=1", "submit"] {
            let reply = request(&mut app, json!({"op":"action","name":"plugin_dialog","value":asked}));
            assert_eq!(reply["code"], "person_only", "{asked}: {reply}");
        }
        assert!(heard().is_empty());
        assert!(!app.plugins.plugin_dialog_state.as_ref().expect("open").bool_values["always"]);
        let reply = request(&mut app, json!({"op":"action","name":"plugin_dialog","value":"cancel"}));
        assert_ne!(reply["code"], "person_only", "{reply}");
        assert!(app.plugins.plugin_dialog_state.is_none());
        open(&mut app);
        let _ = app.update(Message::PluginDialog(D::Submit));
        assert!(app.plugins.plugin_dialog_state.is_none());
    }

    #[test]
    fn direct_user_input_takes_command_ownership() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"start","cmd":"LINE"}));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        let result = request(
            &mut app,
            json!({"op":"input","kind":"point","point":[10.,0.,0.]}),
        );
        assert_eq!(result["code"], "command_busy");
        assert_eq!(result["command"], "LINE");
        assert_eq!(
            result["owner_client_id"],
            Value::Null,
            "the user holds it now"
        );
    }
    #[test]
    fn control_preserves_other_documents_and_waits_for_async_open() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 3"}));
        let id = app.control_state()["document_id"].as_u64().unwrap();
        let path = std::env::temp_dir().join(format!("ocs-control-{}.dxf", session_id()));
        assert_eq!(
            request(&mut app, json!({"op":"save","path":path}))["ok"],
            true
        );
        request(&mut app, json!({"op":"new"}));
        let opened = request(&mut app, json!({"op":"open","path":path}));
        assert_eq!(opened["status"], "completed", "{opened}");
        assert!(app.tabs.iter().any(|t| t.id == id));
        assert_eq!(
            app.tabs[app.active_tab].scene.session.document.entities().count(),
            1
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn open_with_missing_xrefs_succeeds_and_lists_every_reference() {
        let mut doc = document::Document::new();
        for name in ["Grid Plan", "Wall Base"] {
            let mut record = document::tables::BlockRecord::new(name);
            record.flags.is_xref = true;
            record.xref_path = format!("missing-dir/{name}.dwg");
            doc.block_records.add(record).unwrap();
        }
        let bytes = crate::io::save_to_bytes(&doc, "dwg", doc.version).unwrap();
        let path = std::env::temp_dir().join(format!("ocs-xref-open-{}.dwg", session_id()));
        std::fs::write(&path, bytes).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        let opened = request(&mut app, json!({"op":"open","path":path}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(opened["ok"], true, "{opened}");
        let xrefs = opened["state"]["xrefs"].as_array().unwrap();
        assert_eq!(xrefs.len(), 2, "{opened}");
        assert!(xrefs.iter().all(|x| x["status"] == "not_found"), "{opened}");
    }

    /// A picture whose file is gone is named like a missing reference; one
    /// that lies in its folder beside the drawing is not.
    #[test]
    fn open_with_a_missing_picture_names_it() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("Maps")).unwrap();
        std::fs::write(folder.path().join("Maps/here.png"), b"x").unwrap();
        let mut doc = document::Document::new();
        for name in ["here.png", "gone.png"] {
            let handle = doc.allocate_handle();
            let stored = format!("/no/such/place/Maps/{name}");
            let mut definition = document::objects::ImageDefinition::with_dimensions(&stored, 10, 10);
            definition.handle = handle;
            doc.objects.insert(handle, document::objects::ObjectType::ImageDefinition(definition));
            let mut image = document::entities::RasterImage::new(
                &stored,
                document::types::Vector3::new(0.0, 0.0, 0.0),
                10.0,
                10.0,
            );
            image.definition_handle = Some(handle);
            doc.add_entity(document::EntityType::RasterImage(Box::new(image))).unwrap();
        }
        let path = folder.path().join("site.dwg");
        crate::io::save(&doc, &path).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        let opened = request(&mut app, json!({"op":"open","path":path}));
        assert_eq!(opened["ok"], true, "{opened}");
        let missing: Vec<_> = opened["state"]["xrefs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| (entry["name"].as_str().unwrap(), entry["status"].as_str().unwrap()))
            .collect();
        assert_eq!(missing, [("gone.png", "not_found")], "{opened}");
        let said = app.command_line.history_plain_text();
        assert!(said.contains("/no/such/place/Maps/gone.png"), "{said}");
    }

    #[test]
    fn open_from_bytes_validates_the_request() {
        let ok = open_bytes_request(&json!({"name":"C:\\plans\\plan.dwg","data_base64":"AAEC"}));
        assert_eq!(ok, Ok(("plan.dwg".to_string(), vec![0, 1, 2])));
        for (req, error) in [
            (json!({"data_base64":"AAEC"}), "Missing name"),
            (json!({"name":"dir/","data_base64":"AAEC"}), "Missing name"),
            (
                json!({"name":"a.dwg","data_base64":""}),
                "data_base64 is empty",
            ),
        ] {
            assert_eq!(
                open_bytes_request(&req).unwrap_err()["error"],
                error,
                "{req}"
            );
        }
        let bad = open_bytes_request(&json!({"name":"a.dwg","data_base64":"not base64!"}));
        assert_eq!(bad.unwrap_err()["code"], "invalid_request");
    }
    #[test]
    fn font_register_validates_the_request() {
        let ok = font_register_request(
            &json!({"file_name":"C:\\Fonts\\Brand.ttf","data_base64":"AAEC"}),
        );
        assert_eq!(ok, Ok(("Brand.ttf".to_string(), vec![0, 1, 2])));
        for req in [
            json!({"data_base64":"AAEC"}),
            json!({"file_name":"fonts/","data_base64":"AAEC"}),
            json!({"file_name":"a.ttf","data_base64":""}),
            json!({"file_name":"a.ttf","data_base64":"not base64!"}),
        ] {
            assert_eq!(
                font_register_request(&req).unwrap_err()["code"],
                "invalid_request",
                "{req}"
            );
        }
    }

    #[test]
    fn font_register_makes_a_style_file_resolve() {
        use base64::Engine as _;
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/web/fonts/greek.ttf"))
            .expect("bundled web font");
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let reply = request(
            &mut app,
            json!({
                "op":"font_register",
                "file_name":"Control-Registered.ttf",
                "data_base64": base64::engine::general_purpose::STANDARD.encode(&bytes),
            }),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let family = reply["result"]["family"]
            .as_str()
            .expect("family")
            .to_string();
        assert!(reply["result"]["faces"].as_u64().unwrap() >= 1, "{reply}");
        assert_eq!(
            crate::scene::text::sysfont::family_for_reference("control-registered.ttf"),
            Some(family)
        );

        let refused = request(
            &mut app,
            json!({"op":"font_register","file_name":"x.ttf","data_base64":"AAEC"}),
        );
        assert_eq!(refused["code"], "font_invalid", "{refused}");
    }

    #[test]
    fn open_from_bytes_is_refused_natively_without_touching_documents() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let tabs = app.tabs.len();
        let reply = request(
            &mut app,
            json!({"op":"open","name":"a.dxf","data_base64":"AAEC"}),
        );
        assert_eq!(reply["code"], "invalid_request", "{reply}");
        assert_eq!(app.tabs.len(), tabs);
        assert!(app.file_jobs.opening.is_none());
    }

    #[test]
    fn point_steps_that_take_keywords_accept_points() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 3"}));
        request(&mut app, json!({"op":"select","type":"CIRCLE"}));
        let started = request(&mut app, json!({"op":"start","cmd":"MOVE"}));
        assert_eq!(started["status"], "waiting_input", "{started}");
        let command = &started["state"]["command"];
        let accepts = command["accepts"].as_array().unwrap();
        assert!(accepts.contains(&json!("point")), "{command}");
        assert!(accepts.contains(&json!("token")), "{command}");
        assert_eq!(command["input_example"]["kind"], "point");
        let base = request(
            &mut app,
            json!({"op":"input","kind":"point","point":[0.,0.,0.]}),
        );
        assert_eq!(base["status"], "waiting_input", "{base}");
        let moved = request(
            &mut app,
            json!({"op":"input","kind":"point","point":[0.,-10.,0.]}),
        );
        assert_eq!(moved["status"], "completed", "{moved}");
        let circle = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .find_map(|e| match e {
                document::EntityType::Circle(c) => Some(c.center.y),
                _ => None,
            });
        assert_eq!(circle, Some(-10.0));
    }

    #[test]
    fn embed_image_op_places_an_ole2frame_and_undoes_it() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let img = image::RgbaImage::from_pixel(40, 30, image::Rgba([9, 9, 9, 255]));
        let path = std::env::temp_dir().join(format!("ocs-embed-{}.png", session_id()));
        img.save(&path).unwrap();

        let response = request(
            &mut app,
            json!({"op":"embed_image","path":path.to_string_lossy(),"at":[0,0,0],"width":20}),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let handle = response["result"]["handle"].as_str().unwrap().to_string();
        assert_eq!(response["result"]["kind"], "Ole2Frame");
        let ole_count = |app: &OpenCADStudio| {
            app.tabs[app.active_tab]
                .scene
                .session.document
                .entities()
                .filter(|e| matches!(e, document::EntityType::Ole2Frame(_)))
                .count()
        };
        assert_eq!(ole_count(&app), 1);

        // The entity must be queryable like any other and undoable as one step.
        let queried = app.automation_op(
            json!({"op":"entities","type":"OLE2FRAME"})
                .to_string()
                .as_str(),
        );
        assert_eq!(queried["total"], 1, "{queried}");
        request(&mut app, json!({"op":"undo"}));
        assert_eq!(ole_count(&app), 0);
        let _ = std::fs::remove_file(path);
        let _ = handle;
    }

    #[test]
    fn embed_image_calibrates_from_source_and_target_points() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let img = image::RgbaImage::from_pixel(100, 100, image::Rgba([12, 12, 12, 255]));
        let path = std::env::temp_dir().join(format!("ocs-embed-calib-{}.png", session_id()));
        img.save(&path).unwrap();

        // 2 points on image: bottom-left (0, 100) and bottom-right (100, 100)
        // Target CAD points: (10.0, 20.0) and (210.0, 20.0) -> scale = 200/100 = 2.0
        let response = request(
            &mut app,
            json!({
                "op": "embed_image",
                "path": path.to_string_lossy(),
                "linked": true,
                "source_points": [[0, 100], [100, 100]],
                "target_points": [[10.0, 20.0], [210.0, 20.0]]
            }),
        );
        assert_eq!(response["status"], "completed", "{response}");
        assert_eq!(response["result"]["kind"], "RasterImage");
        assert_eq!(response["result"]["width"], 200.0);
        assert_eq!(response["result"]["height"], 200.0);
        let at = response["result"]["at"].as_array().unwrap();
        assert_eq!(at[0], 10.0);
        assert_eq!(at[1], 20.0);
        let _ = std::fs::remove_file(path);
    }

    fn user_select_pick(app: &mut OpenCADStudio, kind: &str) -> String {
        let handle = app.automation_op(
            format!(r#"{{"op":"query","type":"{kind}","detail":"summary"}}"#).as_str(),
        )["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        let value = u64::from_str_radix(&handle, 16).unwrap();
        app.tabs[app.active_tab]
            .scene
            .select_entity(document::Handle::new(value), false);
        handle
    }

    fn user_select_result(app: &mut OpenCADStudio, request_id: &str) -> Value {
        app.control_request(json!({"op":"operation","request_id":request_id}))
            .0
    }

    #[test]
    fn user_select_stays_running_until_the_user_confirms_then_returns_entities() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        assert_eq!(
            request(&mut app, json!({"op":"new"}))["status"],
            "completed"
        );
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
        let asked = request(
            &mut app,
            json!({"op":"user_select","request_id":"us-1","type":"LINE"}),
        );
        assert_eq!(asked["status"], "running", "{asked}");
        // A second request waits like any other mutation while one is open.
        let busy = request(&mut app, json!({"op":"user_select","request_id":"us-2"}));
        assert_eq!(busy["code"], "busy", "{busy}");
        // The person picks the line in the viewport and presses Enter.
        let handle = user_select_pick(&mut app, "LINE");
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        let done = user_select_result(&mut app, "us-1");
        assert_eq!(done["status"], "completed", "{done}");
        assert_eq!(done["result"]["cancelled"], false);
        assert_eq!(done["result"]["count"], 1);
        assert_eq!(done["result"]["handles"][0], json!(handle));
        assert_eq!(done["result"]["entities"][0]["type"], "Line");
        // detail defaults to full, so the whole entity object rides along.
        assert!(
            done["result"]["entities"][0]["properties"].is_object(),
            "{done}"
        );
    }

    #[test]
    fn user_select_hands_over_constraints_from_geometry_detail_up() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
        request(
            &mut app,
            json!({"op":"user_select","request_id":"us-c","type":"LINE"}),
        );
        let handle = user_select_pick(&mut app, "LINE");
        app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set_mut(
                crate::scene::parametric_constraints::ParametricScope::ModelSpace,
            )
            .add(
                crate::scene::parametric_constraints::ConstraintKind::Fixed,
                vec![crate::scene::parametric_constraints::ParametricRef::whole(
                    document::Handle::new(u64::from_str_radix(&handle, 16).unwrap()),
                )],
                None,
            );
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        let done = user_select_result(&mut app, "us-c");
        assert_eq!(
            done["result"]["entities"][0]["constraints"],
            json!([{"kind":"Fixed","participants":[handle],"enabled":true,"conflict":null,"form":null}]),
            "{done}"
        );

        // A summary hand-over stays identity-only.
        request(
            &mut app,
            json!({"op":"user_select","request_id":"us-cs","type":"LINE","detail":"summary"}),
        );
        user_select_pick(&mut app, "LINE");
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        let done = user_select_result(&mut app, "us-cs");
        assert!(
            done["result"]["entities"][0].get("constraints").is_none(),
            "{done}"
        );
    }

    #[test]
    fn user_select_filter_deselects_entities_outside_the_request() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
        request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 5"}));
        request(
            &mut app,
            json!({"op":"user_select","request_id":"us-f","type":"CIRCLE"}),
        );
        user_select_pick(&mut app, "LINE");
        user_select_pick(&mut app, "CIRCLE");
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        let done = user_select_result(&mut app, "us-f");
        assert_eq!(done["status"], "completed", "{done}");
        assert_eq!(done["result"]["count"], 1);
        assert_eq!(done["result"]["ignored"], 1);
        assert_eq!(done["result"]["entities"][0]["type"], "Circle");
        // The filtered-out pick is deselected in the drawing too.
        assert_eq!(
            app.tabs[app.active_tab]
                .scene
                .selected_handles_in_order()
                .len(),
            1
        );
    }

    #[test]
    fn user_select_escape_cancels_and_an_empty_enter_confirms_zero() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
        request(&mut app, json!({"op":"user_select","request_id":"us-x"}));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let cancelled = user_select_result(&mut app, "us-x");
        assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
        assert_eq!(cancelled["result"]["cancelled"], true);
        assert_eq!(cancelled["result"]["count"], 0);
        // An immediate Enter with nothing picked answers the
        // request with an empty set rather than hanging forever.
        request(&mut app, json!({"op":"user_select","request_id":"us-e"}));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        let empty = user_select_result(&mut app, "us-e");
        assert_eq!(empty["result"]["cancelled"], false, "{empty}");
        assert_eq!(empty["result"]["count"], 0);
        // A client can also retract its own request programmatically.
        request(&mut app, json!({"op":"user_select","request_id":"us-c"}));
        let retracted = request(&mut app, json!({"op":"cancel","request_id":"us-c-x"}));
        assert_eq!(retracted["status"], "cancelled", "{retracted}");
        assert_eq!(retracted["result"]["cancelled"], true, "{retracted}");
    }

    #[test]
    fn user_select_request_is_printed_and_stays_visible_until_answered() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
        request(
            &mut app,
            json!({"op":"user_select","request_id":"us-ui","type":"LINE","prompt":"Chọn block"}),
        );
        // The message list names the request — who asked and what for.
        let last = app.command_line.history.last().unwrap();
        assert!(
            last.text.contains("us-ui") && last.text.contains("Chọn block"),
            "{last:?}"
        );
        // The end-of-update driver pins that line so it cannot fade away
        // while the pick is still open.
        let label = app.pending_pick_label().expect("pending label");
        app.command_line.set_step_prompt(Some(label));
        assert!(
            app.command_line.history.last().unwrap().pinned,
            "{:?}",
            app.command_line.history.last().unwrap()
        );
        // The person answers: the line un-pins and the resolution is printed
        // with the same identity.
        user_select_pick(&mut app, "LINE");
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        assert!(app.pending_pick_label().is_none());
        let tail: Vec<String> = app
            .command_line
            .history
            .iter()
            .rev()
            .take(3)
            .map(|e| e.text.clone())
            .collect();
        assert!(
            tail.iter()
                .any(|t| t.contains("us-ui") && t.contains("1 object(s)")),
            "{tail:?}"
        );
    }

    #[test]
    fn user_select_requires_a_gui_window() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let reply = request(&mut app, json!({"op":"user_select","request_id":"us-h"}));
        assert_eq!(reply["code"], "gui_required", "{reply}");
    }

    #[test]
    fn getpoint_resolves_with_the_clicked_point_and_esc_cancels() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        request(&mut app, json!({"op":"new"}));
        let asked = request(
            &mut app,
            json!({"op":"getpoint","request_id":"gp-1","prompt":"Chọn vị trí QR"}),
        );
        assert_eq!(asked["status"], "running", "{asked}");
        // While the pick is pending, everything else waits.
        let busy = request(&mut app, json!({"op":"getpoint","request_id":"gp-2"}));
        assert_eq!(busy["code"], "busy", "{busy}");
        // The person clicks: the snapped world point under the cursor is the
        // answer, and the click leaves the selection untouched.
        app.tabs[app.active_tab].last_cursor_world = glam::DVec3::new(125.5, 64.25, 0.0);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        let done = user_select_result(&mut app, "gp-1");
        assert_eq!(done["status"], "completed", "{done}");
        assert_eq!(done["result"]["point"], json!([125.5, 64.25, 0.0]));
        // Escape with no request pending is still just Escape.
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        // A second pick parks again and cancels on Escape.
        request(&mut app, json!({"op":"getpoint","request_id":"gp-3"}));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let cancelled = user_select_result(&mut app, "gp-3");
        assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
        assert_eq!(cancelled["result"]["cancelled"], true);
    }

    #[test]
    fn getpoint_snap_marker_and_snapped_answer_while_pending() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,0"}));
        let i = app.active_tab;
        {
            let tab = &mut app.tabs[i];
            tab.scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
            tab.scene.sync_tiles_from_panes(1920.0, 1080.0);
            tab.scene.fit_all(); // bring the line into the pane so snaps can hit
        }
        // Park a client pick: with no command running, a cursor move must
        // still run the object-snap engine so the marker shows and the
        // click hands the snapped point back.
        let asked = request(
            &mut app,
            json!({"op":"getpoint","request_id":"gp-snap","prompt":"Chọn góc"}),
        );
        assert_eq!(asked["status"], "running", "{asked}");

        // Screen position of the line's endpoint through the live camera.
        let endpoint = glam::DVec3::new(100.0, 0.0, 0.0);
        let (sx, sy) = {
            let cam = app.tabs[i].scene.view_state.camera.borrow();
            let bounds = iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            };
            let view = cam.view_proj_rte(bounds);
            let eye = cam.eye();
            let ndc = view.project_point3((endpoint - eye).as_vec3());
            (
                (ndc.x + 1.0) * 0.5 * bounds.width,
                (1.0 - ndc.y) * 0.5 * bounds.height,
            )
        };
        let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(
            sx as f32, sy as f32,
        ))));

        assert!(
            app.tabs[i].snap_result.is_some(),
            "no object-snap marker while a getpoint is pending"
        );
        let snapped = app.tabs[i].last_cursor_world;
        assert!(
            (snapped - endpoint).length() < 1e-6,
            "cursor point not snapped to the endpoint: {snapped:?}"
        );

        // The click answers the pick with the snapped endpoint.
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        let done = user_select_result(&mut app, "gp-snap");
        assert_eq!(done["status"], "completed", "{done}");
        assert_eq!(done["result"]["point"], json!([100.0, 0.0, 0.0]));
    }

    #[test]
    fn user_select_snap_marker_shows_while_pending() {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,0"}));
        let i = app.active_tab;
        {
            let tab = &mut app.tabs[i];
            tab.scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
            tab.scene.sync_tiles_from_panes(1920.0, 1080.0);
            tab.scene.fit_all();
        }
        let asked = request(
            &mut app,
            json!({"op":"user_select","request_id":"us-snap","prompt":"Chọn trường","clear":true}),
        );
        assert_eq!(asked["status"], "running", "{asked}");

        let endpoint = glam::DVec3::new(100.0, 0.0, 0.0);
        let (sx, sy) = {
            let cam = app.tabs[i].scene.view_state.camera.borrow();
            let bounds = iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            };
            let view = cam.view_proj_rte(bounds);
            let eye = cam.eye();
            let ndc = view.project_point3((endpoint - eye).as_vec3());
            (
                (ndc.x + 1.0) * 0.5 * bounds.width,
                (1.0 - ndc.y) * 0.5 * bounds.height,
            )
        };
        let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(
            sx as f32, sy as f32,
        ))));
        assert!(
            app.tabs[i].snap_result.is_some(),
            "no object-snap marker while a user_select is pending"
        );

        // The pick itself stays entity-based: selecting the line + Enter still
        // answers the request — the marker must not break selection.
        let handle = app.automation_op(r#"{"op":"query","type":"LINE","detail":"summary"}"#)
            ["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        let value = u64::from_str_radix(&handle, 16).unwrap();
        app.tabs[i]
            .scene
            .select_entity(document::Handle::new(value), false);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
        let done = user_select_result(&mut app, "us-snap");
        assert_eq!(done["status"], "completed", "{done}");
        assert_eq!(done["result"]["count"], 1);
    }

    #[test]
    fn get_selection_reports_insert_block_and_position() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
        let line = app.automation_op(r#"{"op":"query","type":"LINE","detail":"summary"}"#)
            ["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        // A title-block-style definition with one placed reference.
        request(
            &mut app,
            json!({"op":"block_define","name":"A3","base":[0,0],"handles":[line]}),
        );
        let insert = app.automation_op(r#"{"op":"query","type":"Insert","detail":"summary"}"#)
            ["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        app.automation_op(&format!(r#"{{"op":"select","handles":["{insert}"]}}"#));
        let read = request(&mut app, json!({"op":"get_selection"}));
        assert_eq!(read["status"], "completed", "{read}");
        assert_eq!(read["result"]["count"], 1);
        let entity = &read["result"]["entities"][0];
        assert_eq!(entity["type"], "Block Reference");
        assert_eq!(entity["block"], "A3");
        assert!(entity["position"].is_array(), "{entity}");
        // Non-inserts answer null for the block field.
        app.tabs[app.active_tab].scene.session.deselect_all();
        let circle = request(
            &mut app,
            json!({"op":"entities_create","entities":[{"type":"Circle","center":[0,0],"radius":2}]}),
        );
        let circle_handle = circle["result"]["handles"][0].as_str().unwrap().to_owned();
        app.automation_op(&format!(
            r#"{{"op":"select","handles":["{circle_handle}"]}}"#
        ));
        let read = request(&mut app, json!({"op":"get_selection"}));
        assert_eq!(read["result"]["count"], 1);
        assert_eq!(read["result"]["entities"][0]["block"], Value::Null);
        assert_eq!(read["result"]["entities"][0]["constraints"], json!([]));
        app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set_mut(
                crate::scene::parametric_constraints::ParametricScope::ModelSpace,
            )
            .add(
                crate::scene::parametric_constraints::ConstraintKind::Fixed,
                vec![crate::scene::parametric_constraints::ParametricRef::whole(
                    document::Handle::new(u64::from_str_radix(&circle_handle, 16).unwrap()),
                )],
                None,
            );
        let read = request(&mut app, json!({"op":"get_selection"}));
        assert_eq!(
            read["result"]["entities"][0]["constraints"],
            json!([{"kind": "Fixed", "participants": [circle_handle], "enabled": true, "conflict": null, "form": null}]),
            "{read}"
        );
    }

    #[test]
    fn plot_op_applies_per_layer_lineweights() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        {
            let scene = &mut app.tabs[app.active_tab].scene;
            // Two layers set to different pen weights; entities fully ByLayer.
            for (name, weight) in [
                ("THIN", document::types::LineWeight::Value(13)),
                ("THICK", document::types::LineWeight::Value(50)),
            ] {
                let mut layer = document::tables::Layer::new(name);
                layer.line_weight = weight;
                let _ = scene.session.document.layers.add(layer);
            }
            for (name, origin) in [("THIN", 0.0), ("THICK", 3000.0)] {
                let mut line = document::entities::Line::new();
                line.common.layer = name.to_string();
                line.start = document::types::Vector3::new(origin, origin, 0.0);
                line.end = document::types::Vector3::new(origin + 3000.0, origin + 2000.0, 0.0);
                scene.add_entity(document::EntityType::Line(line));
            }
        }

        let pdf = std::env::temp_dir().join(format!("ocs-plot-lw-{}.pdf", std::process::id()));
        let response = request(
            &mut app,
            json!({"op":"plot","path":pdf.to_string_lossy(),"plot_style":"monochrome.ctb"}),
        );
        assert_eq!(response["status"], "completed", "{response}");

        // The plotted PDF carries two distinct pen widths — the per-layer
        // 0.13 mm / 0.50 mm hierarchy survives the plot style at its true
        // ratio; the screen's 1 px floor does not reach the plot (#1749).
        let text =
            crate::output::pdf_export::pdf_stream_text(&std::fs::read(&pdf).expect("pdf written"));
        let tokens: Vec<&str> = text.split_whitespace().collect();
        let mut widths: Vec<f32> = tokens
            .windows(2)
            .filter_map(|pair| {
                if pair[1] == "w" {
                    pair[0].parse::<f32>().ok()
                } else {
                    None
                }
            })
            .collect();
        widths.sort_by(|a, b| a.partial_cmp(b).unwrap());
        widths.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        widths.retain(|width| *width > 0.2);
        assert_eq!(
            widths.len(),
            2,
            "two layer weights in the plotted PDF: {widths:?}"
        );
        assert!(
            (widths[1] / widths[0] - 50.0 / 13.0).abs() < 0.15,
            "0.50 mm vs 0.13 mm hierarchy: {widths:?}"
        );
        let _ = std::fs::remove_file(&pdf);
    }

    #[test]
    fn plot_op_geopdf_preserves_model_pages_in_single_mixed_and_per_page_pdfs() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,80"}));
        app.tabs[app.active_tab]
            .scene
            .session.document
            .header
            .insertion_units = 6;
        let crs = crate::io::crs::CrsDefinition::from_epsg(5514).unwrap();
        crate::io::crs::set_document_crs(&mut app.tabs[app.active_tab].scene.session.document, &crs)
            .unwrap();
        app.plot_ui.plot_dialog.geopdf = true;
        // The destination extension, not this stale device selection, decides
        // whether the output is PDF and needs GeoPDF validation.
        app.plot_ui.plot_dialog.file_svg = true;
        let model_index = app.tabs[app.active_tab]
            .scene
            .layout_names()
            .iter()
            .position(|name| name == "Model")
            .unwrap();
        let vp_by_page = |path: &std::path::Path| {
            let pdf = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(
                std::fs::read(path).expect("plot PDF"),
            ))
            .unwrap();
            pdf.pages()
                .iter()
                .map(|page| crate::io::geopdf::is_geospatial(page))
                .collect::<Vec<_>>()
        };

        for (kind, layout) in [("model", "Model"), ("mixed", "all")] {
            let path = std::env::temp_dir().join(format!(
                "ocs-geopdf-control-{kind}-{}.pdf",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&path);
            let mut plot = json!({"op":"plot","layout":layout,"path":path.to_string_lossy()});
            if kind == "mixed" {
                // Paper-space non-Layout areas are deliberately plain. They
                // must not inherit the model page's GeoPDF eligibility check.
                plot["area"] = "window".into();
                plot["window"] = json!([0, 0, 297, 210]);
            }
            let response = request(&mut app, plot);
            assert_eq!(response["status"], "completed", "{response}");
            let flags = vp_by_page(&path);
            if kind == "model" {
                assert_eq!(flags, [true]);
            } else {
                assert!(flags.len() > 1);
                assert!(flags[model_index]);
                assert!(flags
                    .iter()
                    .enumerate()
                    .all(|(index, vp)| { index == model_index || !vp }));
            }
            let _ = std::fs::remove_file(&path);
        }

        let path = std::env::temp_dir().join(format!(
            "ocs-geopdf-control-per-page-{}.pdf",
            std::process::id()
        ));
        let response = request(
            &mut app,
            json!({
                "op":"plot",
                "layout":"all",
                "per_page":true,
                "path":path.to_string_lossy(),
                "area":"window",
                "window":[0,0,297,210]
            }),
        );
        assert_eq!(response["status"], "completed", "{response}");
        for file in response["result"]["files"].as_array().unwrap() {
            let path = std::path::Path::new(file["path"].as_str().unwrap());
            assert_eq!(vp_by_page(path), [file["layout"] == "Model"]);
            let _ = std::fs::remove_file(path);
        }
    }

    fn vp_by_page(bytes: Vec<u8>) -> Vec<bool> {
        let pdf = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(bytes)).unwrap();
        pdf.pages()
            .iter()
            .map(|page| crate::io::geopdf::is_geospatial(page))
            .collect()
    }

    #[test]
    fn plot_op_geopdf_missing_crs_falls_back_to_plain_pdf_and_blocks_nothing() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,80"}));
        app.plot_ui.plot_dialog.geopdf = true;
        app.plot_ui.plot_dialog.file_svg = true;
        let pdf = std::env::temp_dir().join(format!(
            "ocs-geopdf-control-missing-crs-{}.pdf",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&pdf);

        // A drawing without a CRS exports as an ordinary plain PDF; the
        // GeoPDF opt-in neither fails the plot nor writes geospatial metadata.
        let response = request(&mut app, json!({"op":"plot","path":pdf.to_string_lossy()}));
        assert_eq!(response["status"], "completed", "{response}");
        assert!(pdf.exists(), "{response}");
        assert_eq!(
            vp_by_page(std::fs::read(&pdf).expect("fallback PDF")),
            [false]
        );
        let _ = std::fs::remove_file(&pdf);

        let svg = std::env::temp_dir().join(format!(
            "ocs-geopdf-control-missing-crs-{}.svg",
            std::process::id()
        ));
        let response = request(&mut app, json!({"op":"plot","path":svg.to_string_lossy()}));
        assert_eq!(response["status"], "completed", "{response}");
        roxmltree::Document::parse(&std::fs::read_to_string(&svg).unwrap()).unwrap();
        let _ = std::fs::remove_file(&svg);
    }

    #[test]
    fn plot_op_svg_text_as_outlines_uses_vector_paths() {
        let svg = std::env::temp_dir().join(format!("ocs-outline-{}.svg", std::process::id()));
        let mut svg_text = String::new();
        let mut stable = false;
        for _ in 0..8 {
            let mut app = OpenCADStudio::new_for_test();
            request(&mut app, json!({"op":"new"}));
            let generation = crate::scene::text::sdf_atlas::generation();
            let text = document::entities::MText::with_value(
                "OUTLINE",
                document::types::Vector3::new(10.0, 10.0, 0.0),
            );
            app.tabs[app.active_tab]
                .scene
                .add_entity(document::EntityType::MText(Box::new(text)));
            let response = request(
                &mut app,
                json!({"op":"plot","path":svg.to_string_lossy(),"text_as_outlines":true}),
            );
            assert_eq!(response["status"], "completed", "{response}");
            svg_text = std::fs::read_to_string(&svg).expect("SVG written");
            if crate::scene::text::sdf_atlas::generation() == generation {
                stable = true;
                break;
            }
        }
        assert!(stable, "glyph atlas did not stabilize after eight attempts");
        assert!(!svg_text.contains("<text"));
        assert!(!svg_text.contains("font-family"));
        assert!(svg_text.contains("<path"));
        roxmltree::Document::parse(&svg_text).expect("well-formed outline SVG");
        let _ = std::fs::remove_file(&svg);
    }

    #[test]
    fn plot_op_applies_ctb_colors_through_layer_aci() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        {
            let scene = &mut app.tabs[app.active_tab].scene;
            // Frame layer carries the classic cyan ACI 4; its entity is ByLayer.
            let mut frame = document::tables::Layer::new("FRAME-CYAN");
            frame.color = document::types::Color::Index(4);
            let _ = scene.session.document.layers.add(frame);
            let mut frame_line = document::entities::Line::new();
            frame_line.common.layer = "FRAME-CYAN".to_string();
            frame_line.start = document::types::Vector3::new(0.0, 0.0, 0.0);
            frame_line.end = document::types::Vector3::new(3000.0, 0.0, 0.0);
            scene.add_entity(document::EntityType::Line(frame_line));

            // An explicit red ACI 1 and a true-color green: index must map
            // through the CTB, the true color must stay RGB (aci 0).
            let mut red = document::entities::Line::new();
            red.common.color = document::types::Color::Index(1);
            red.start = document::types::Vector3::new(0.0, 1000.0, 0.0);
            red.end = document::types::Vector3::new(3000.0, 1000.0, 0.0);
            scene.add_entity(document::EntityType::Line(red));

            let mut true_color = document::entities::Line::new();
            true_color.common.color = document::types::Color::from_true_color_value(0x0000FF00);
            true_color.start = document::types::Vector3::new(0.0, 2000.0, 0.0);
            true_color.end = document::types::Vector3::new(3000.0, 2000.0, 0.0);
            scene.add_entity(document::EntityType::Line(true_color));
        }

        let pdf = std::env::temp_dir().join(format!("ocs-plot-aci-{}.pdf", std::process::id()));
        let response = request(
            &mut app,
            json!({"op":"plot","path":pdf.to_string_lossy(),"plot_style":"monochrome.ctb"}),
        );
        assert_eq!(response["status"], "completed", "{response}");

        let text =
            crate::output::pdf_export::pdf_stream_text(&std::fs::read(&pdf).expect("pdf written"));
        // Monochrome maps every index colour (ByLayer cyan frame, explicit
        // red) to black; the true-color line keeps its RGB by definition.
        assert!(
            !text.contains("0.0 1.0 1.0 rg") && !text.contains("0.0 1.0 1.0 RG"),
            "cyan frame must be CTB-mapped to monochrome"
        );
        assert!(
            !text.contains("1.0 0.0 0.0 rg") && !text.contains("1.0 0.0 0.0 RG"),
            "explicit red must be CTB-mapped to monochrome"
        );
        assert!(
            text.contains("0.0 1.0 0.0 rg") || text.contains("0.0 1.0 0.0 RG"),
            "true-color line keeps its RGB (aci 0 is not CTB-mapped)"
        );
        assert!(
            text.contains("0.0 0.0 0.0 rg") || text.contains("0.0 0.0 0.0 RG"),
            "monochrome strokes must plot black"
        );

        // Without a plot style the same drawing keeps its colours: the cyan
        // frame plots as the dark-blue print remap, the red line stays red.
        let plain =
            std::env::temp_dir().join(format!("ocs-plot-aci-plain-{}.pdf", std::process::id()));
        let response = request(
            &mut app,
            json!({"op":"plot","path":plain.to_string_lossy()}),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let text =
            crate::output::pdf_export::pdf_stream_text(&std::fs::read(&plain).expect("pdf written"));
        let color_ops: Vec<[f32; 3]> = {
            let tokens: Vec<&str> = text.split_whitespace().collect();
            tokens
                .windows(4)
                .filter_map(|quad| {
                    if quad[3] != "rg" && quad[3] != "RG" {
                        return None;
                    }
                    Some([
                        quad[0].parse::<f32>().ok()?,
                        quad[1].parse::<f32>().ok()?,
                        quad[2].parse::<f32>().ok()?,
                    ])
                })
                .collect()
        };
        let near = |color: &[f32; 3], target: [f32; 3]| {
            color
                .iter()
                .zip(target)
                .all(|(channel, expected)| (channel - expected).abs() < 0.02)
        };
        assert!(
            color_ops.iter().any(|c| near(c, [0.0, 1.0, 1.0])),
            "unstyled cyan frame keeps its colour on paper (#1926): {color_ops:?}"
        );
        assert!(
            color_ops.iter().any(|c| near(c, [1.0, 0.0, 0.0])),
            "unstyled red line keeps its colour: {color_ops:?}"
        );
        assert!(
            color_ops.iter().any(|c| near(c, [0.0, 1.0, 0.0])),
            "unstyled true-color line keeps its colour: {color_ops:?}"
        );
        let _ = std::fs::remove_file(&pdf);
        let _ = std::fs::remove_file(&plain);
    }

    #[test]
    fn plot_op_applies_svg_stroke_and_explicit_plot_overrides() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,100"}));
        let mut widths = Vec::new();
        for scale_lineweights in [false, true] {
            let svg = std::env::temp_dir().join(format!(
                "ocs-stroke-options-{}-{}.svg",
                std::process::id(),
                scale_lineweights
            ));
            let response = request(
                &mut app,
                json!({
                    "op":"plot",
                    "path":svg.to_string_lossy(),
                    "scale":"10:1",
                    "lineweights":true,
                    "scale_lineweights":scale_lineweights,
                    "non_scaling_stroke":true,
                    "shade":"2d wireframe",
                    "paperspace_last":true,
                    "apply_plot_styles":false
                }),
            );
            assert_eq!(response["status"], "completed", "{response}");
            let svg_text = std::fs::read_to_string(&svg).expect("SVG written");
            let document = roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
            let path = document
                .descendants()
                .find(|node| {
                    node.tag_name().name() == "path" && node.attribute("stroke") != Some("none")
                })
                .expect("stroked line");
            assert_eq!(path.attribute("vector-effect"), Some("non-scaling-stroke"));
            widths.push(
                path.attribute("stroke-width")
                    .expect("stroke width")
                    .parse::<f64>()
                    .expect("numeric stroke width"),
            );
            let _ = std::fs::remove_file(&svg);
        }
        assert!(
            (widths[1] / widths[0] - 10.0).abs() < 0.03,
            "scale_lineweights must apply the explicit 10:1 scale: {widths:?}"
        );

        let rejected = request(
            &mut app,
            json!({"op":"plot","path":"/tmp/invalid-shade.svg","shade":"not-a-mode"}),
        );
        assert_eq!(rejected["status"], "failed");
        assert_eq!(rejected["code"], "invalid_value");
    }

    #[test]
    fn plot_op_explicitly_disabled_plot_style_wins_over_requested_table() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let mut line = document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(100.0, 100.0, 0.0),
        );
        line.common.color = document::types::Color::Index(1);
        app.tabs[app.active_tab]
            .scene
            .add_entity(document::EntityType::Line(line));

        for (enabled, expected) in [(false, "#ff0000"), (true, "#000000")] {
            let svg = std::env::temp_dir().join(format!(
                "ocs-plot-style-enabled-{}-{}.svg",
                std::process::id(),
                enabled
            ));
            let response = request(
                &mut app,
                json!({
                    "op":"plot",
                    "path":svg.to_string_lossy(),
                    "plot_style":"monochrome.ctb",
                    "apply_plot_styles":enabled
                }),
            );
            assert_eq!(response["status"], "completed", "{response}");
            let svg_text = std::fs::read_to_string(&svg).expect("SVG written");
            let document = roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
            let stroke = document
                .descendants()
                .find(|node| {
                    node.tag_name().name() == "path" && node.attribute("stroke") != Some("none")
                })
                .and_then(|node| node.attribute("stroke"))
                .expect("stroked line");
            assert_eq!(stroke, expected, "apply_plot_styles={enabled}");
            let _ = std::fs::remove_file(&svg);
        }

        // Repeat on a named layout with a stored enabled table. The explicit
        // false must survive both setup loading and the export-level fallback.
        let scene = &mut app.tabs[app.active_tab].scene;
        scene.set_current_layout("Layout1".into());
        scene.load_current_layout_state();
        let mut paper_line = document::entities::Line::from_points(
            document::types::Vector3::new(10.0, 10.0, 0.0),
            document::types::Vector3::new(100.0, 100.0, 0.0),
        );
        paper_line.common.color = document::types::Color::Index(1);
        scene.add_entity(document::EntityType::Line(paper_line));
        let mut setup = scene.session.plot_settings_for("Layout1").expect("Layout1 setup");
        setup.current_style_sheet = "monochrome.ctb".into();
        setup.flags.plot_plot_styles = true;
        assert!(scene.set_layout_plot_settings("Layout1", &setup));
        for include_requested_table in [false, true] {
            let svg = std::env::temp_dir().join(format!(
                "ocs-layout-style-disabled-{}-{}.svg",
                std::process::id(),
                include_requested_table
            ));
            let response = request(
                &mut app,
                json!({
                    "op":"plot",
                    "layout":"Layout1",
                    "path":svg.to_string_lossy(),
                    "plot_style":if include_requested_table {
                        json!("monochrome.ctb")
                    } else {
                        Value::Null
                    },
                    "apply_plot_styles":false
                }),
            );
            assert_eq!(response["status"], "completed", "{response}");
            let svg_text = std::fs::read_to_string(&svg).expect("SVG written");
            let document = roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
            let stroke = document
                .descendants()
                .find(|node| {
                    node.tag_name().name() == "path" && node.attribute("stroke") != Some("none")
                })
                .and_then(|node| node.attribute("stroke"))
                .expect("stroked paper line");
            assert_eq!(
                stroke, "#ff0000",
                "requested table={include_requested_table}"
            );
            let _ = std::fs::remove_file(&svg);
        }
    }

    /// An unknown `entities_transform` action must come back as a clean
    /// validation error. Pre-fix it reached
    /// `unreachable!("validated by transform()")` (entities.rs:476) and
    /// killed the whole process — over REST, MCP and `--serve` alike —
    /// because validation lived inside the `transform` closure, which the
    /// dispatch match only invokes from some of its arms.
    #[test]
    fn entities_transform_rejects_unknown_actions_without_panicking() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        let handle = lines["entities"][0]["handle"].as_str().unwrap().to_string();

        // Not one of the six whitelisted actions.
        let rejected = request(
            &mut app,
            json!({
                "op":"entities_transform",
                "handles":[handle],
                "action":"explode"
            }),
        );
        assert_eq!(rejected["code"], "invalid_action", "{rejected}");

        // Whitespace-only is unknown too — not a panic.
        let blank = request(
            &mut app,
            json!({
                "op":"entities_transform",
                "handles":[handle],
                "action":"   "
            }),
        );
        assert_eq!(blank["code"], "invalid_action", "{blank}");

        // A valid action is matched case- and whitespace-insensitively.
        let moved = request(
            &mut app,
            json!({
                "op":"entities_transform",
                "handles":[handle],
                "action":" move ",
                "vector":[5,0,0]
            }),
        );
        assert_eq!(moved["ok"], true, "{moved}");
    }

    /// `clip` answers with the lists of what it did, on the default whole space.
    #[test]
    fn clip_cuts_a_line_and_lists_it() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE -50,50 150,50 "}));
        let clipped = request(
            &mut app,
            json!({"op":"clip","boundary":{"rectangle":[0,0,100,100]},"keep":"inside"}),
        );
        assert_eq!(clipped["ok"], true, "{clipped}");
        assert_eq!(clipped["result"]["applied"], true, "{clipped}");
        assert_eq!(clipped["result"]["cut"].as_array().unwrap().len(), 1, "{clipped}");
    }

    /// An object without a closed boundary is refused in the reply, with no
    /// window behind which the client's next step would wait (#5917).
    #[test]
    fn hatch_on_an_open_object_fails_in_the_reply() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE -50,50 150,50 "}));
        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        let line = lines["entities"][0]["handle"].as_str().unwrap().to_string();
        let message = crate::tr!("hatch-cmd", "no-valid-boundary").to_string();

        // As the prompt stands (pick a point), and in its Select objects.
        for option in [None, Some("S")] {
            request(&mut app, json!({"op":"start","cmd":"HATCH"}));
            if let Some(option) = option {
                request(&mut app, json!({"op":"input","kind":"token","text":option}));
            }
            let picked = request(
                &mut app,
                json!({"op":"input","kind":"selection","handles":[line]}),
            );
            assert_eq!(picked["status"], "failed", "{picked}");
            assert_eq!(picked["error"], json!(message), "{picked}");
            assert!(picked["state"]["modal"].is_null(), "{picked}");
            assert_eq!(picked["state"]["command"]["name"], "HATCH", "{picked}");
            request(&mut app, json!({"op":"cancel"}));
        }

        let once = request(&mut app, json!({"op":"command","name":"HATCH","handles":[line]}));
        assert_eq!(once["code"], "command_error", "{once}");
        assert_eq!(once["error"], json!(message), "{once}");
        assert!(app.active_modal.is_none());
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
    }

    fn panel_row_text(app: &OpenCADStudio, label: &str) -> String {
        app.tabs[app.active_tab]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find(|property| property.label == label)
            .map(|property| match &property.value {
                crate::scene::model::object::PropValue::EditText(value)
                | crate::scene::model::object::PropValue::EditNumber(value, _) => value.clone(),
                other => format!("{other:?}"),
            })
            .unwrap_or_else(|| panic!("no {label} row on the panel"))
    }

    /// A transform keeps the selection, so the grip overlay and the Properties
    /// rows must be rebuilt from the moved entity instead of going on
    /// describing the place it occupied when the selection was made. Both are
    /// fed by one snapshot, so a transform that forgets the rebuild leaves the
    /// viewport drawing handles (and the palette reporting a position) for
    /// geometry that is no longer there.
    #[test]
    fn a_transform_rebuilds_the_selected_grips_and_panel() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        let line = lines["entities"][0]["handle"].as_str().unwrap().to_string();
        let defined = request(
            &mut app,
            json!({
                "op":"block_define",
                "name":"PARITY",
                "handles":[line],
                "base":[0,0,0],
                "insert_at":[0,0,0]
            }),
        );
        assert_eq!(defined["ok"], true, "{defined}");
        let insert = defined["result"]["insert"].as_str().unwrap().to_string();
        let selected = request(&mut app, json!({"op":"select","handles":[insert]}));
        assert_eq!(selected["ok"], true, "{selected}");

        let before = request(&mut app, json!({"op":"grips"}));
        assert_eq!(
            before["grips"][0]["point"][0].as_f64(),
            Some(0.0),
            "{before}"
        );

        let moved = request(
            &mut app,
            json!({
                "op":"entities_transform",
                "handles":[insert],
                "action":"move",
                "vector":[25,0,0]
            }),
        );
        assert_eq!(moved["ok"], true, "{moved}");

        let after = request(&mut app, json!({"op":"grips"}));
        assert_eq!(
            after["grips"][0]["point"][0].as_f64(),
            Some(25.0),
            "the grip must follow the moved insert: {after}"
        );

        // Compared against its own rebuild: a panel left behind by the
        // transform no longer matches what the document says right now.
        let stale = panel_row_text(&app, "Position X");
        app.refresh_properties();
        let fresh = panel_row_text(&app, "Position X");
        assert_eq!(stale, fresh, "Position X must describe the moved insert");
    }

    /// Undo answers with what the step changed. An array is one step that
    /// removes every copy it made, and the response has to name them so a
    /// script can see what the step did without re-reading the drawing.
    #[test]
    fn undo_of_an_array_names_the_copies_it_removed() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        let line = lines["entities"][0]["handle"].as_str().unwrap().to_string();
        let defined = request(
            &mut app,
            json!({
                "op":"block_define",
                "name":"PARITY",
                "handles":[line],
                "base":[0,0,0],
                "insert_at":[0,0,0]
            }),
        );
        assert_eq!(defined["ok"], true, "{defined}");
        let insert = defined["result"]["insert"].as_str().unwrap().to_string();
        let arrayed = request(
            &mut app,
            json!({
                "op":"entities_transform",
                "handles":[insert],
                "action":"array",
                "rows":1,
                "columns":3,
                "column_spacing":20
            }),
        );
        assert_eq!(arrayed["ok"], true, "{arrayed}");
        let created = arrayed["result"]["created"].as_array().unwrap();
        assert_eq!(created.len(), 2, "{arrayed}");

        let undo = request(&mut app, json!({"op":"undo"}));
        let changes = undo["changes"]
            .as_array()
            .unwrap_or_else(|| panic!("undo must name what it changed: {undo}"));
        for handle in created {
            assert!(
                changes.iter().any(|change| change["handle"] == *handle),
                "the undo must report copy {handle}: {undo}"
            );
        }
    }

    /// An undo that restores a document-level snapshot — turning entities
    /// into a block definition touches the block table — changes entity
    /// geometry through a path the journal cannot diff. The step still knows
    /// exactly which entities it added and removed, and the response must
    /// carry them instead of answering `changes: null`.
    #[test]
    fn undo_of_a_definition_step_names_the_handles_it_restored() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        let line = lines["entities"][0]["handle"].as_str().unwrap().to_string();
        let defined = request(
            &mut app,
            json!({
                "op":"block_define",
                "name":"PARITY",
                "handles":[line],
                "base":[0,0,0],
                "insert_at":[0,0,0]
            }),
        );
        assert_eq!(defined["ok"], true, "{defined}");
        let insert = defined["result"]["insert"].as_str().unwrap().to_string();

        let undo = request(&mut app, json!({"op":"undo"}));
        let changes = undo["changes"]
            .as_array()
            .unwrap_or_else(|| panic!("undo must name what it changed: {undo}"));
        assert!(
            changes.iter().any(|change| change["handle"] == *insert),
            "the undo must report the erased insert {insert}: {undo}"
        );
        assert!(
            changes.iter().any(|change| change["handle"] == *line),
            "the undo must report the restored line {line}: {undo}"
        );
    }

    /// Only a request that is executing records a history step's account.
    /// An interactive request parks its slot open while the person at the
    /// screen works, and an undo they take then is not that request's doing.
    #[test]
    fn a_history_step_records_nothing_when_no_request_is_routing() {
        let mut app = OpenCADStudio::new_for_test();
        let changes = || vec![(document::Handle::new(1), crate::scene::ChangeKind::Modified)];
        app.control.note_history_changes(changes());
        assert!(
            app.control.take_history_changes().is_none(),
            "an undo at the screen has no response to answer"
        );
        app.control.routing = true;
        app.control.note_history_changes(changes());
        assert_eq!(
            app.control
                .take_history_changes()
                .map(|changes| changes.len()),
            Some(1)
        );
    }

    /// Recalling a saved set replaces the selection, so the grip overlay has
    /// to describe the set that is selected now — it is the same snapshot the
    /// viewport paints and a drag aims from.
    #[test]
    fn loading_a_selection_set_rebuilds_the_grips() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        let first = app.control_request(json!({"op":"query","type":"Line"})).0["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_string();
        request(&mut app, json!({"op":"run","cmd":"LINE 20,0 30,0"}));
        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        let second = lines["entities"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entity| entity["handle"].as_str())
            .find(|handle| **handle != first)
            .unwrap()
            .to_string();

        let selected = request(&mut app, json!({"op":"select","handles":[first]}));
        assert_eq!(selected["ok"], true, "{selected}");
        let before = request(&mut app, json!({"op":"grips"}));
        assert_eq!(
            before["grips"][0]["point"][0].as_f64(),
            Some(0.0),
            "{before}"
        );

        let saved = request(
            &mut app,
            json!({"op":"selection_set_save","name":"SECOND","handles":[second]}),
        );
        assert_eq!(saved["ok"], true, "{saved}");
        let loaded = request(&mut app, json!({"op":"selection_set_load","name":"SECOND"}));
        assert_eq!(loaded["ok"], true, "{loaded}");

        let after = request(&mut app, json!({"op":"grips"}));
        assert_eq!(
            after["grips"][0]["point"][0].as_f64(),
            Some(20.0),
            "the grips must belong to the set that is selected now: {after}"
        );
    }

    fn two_line_handles(app: &mut OpenCADStudio) -> Vec<String> {
        request(app, json!({"op":"new"}));
        request(app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
        request(app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
        let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
        lines["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect()
    }

    fn handle_of(hex: &str) -> document::Handle {
        document::Handle::new(u64::from_str_radix(hex, 16).unwrap())
    }

    /// A set saved by the op is in the drawing, where NAMEDSEL and a save
    /// of the file find it.
    #[test]
    fn a_set_saved_by_the_op_is_in_the_drawing() {
        let mut app = OpenCADStudio::new_for_test();
        let handles = two_line_handles(&mut app);
        let saved = request(
            &mut app,
            json!({"op":"selection_set_save","name":"frame-set","handles":handles}),
        );
        assert_eq!(saved["ok"], true, "{saved}");
        assert_eq!(saved["result"]["count"], 2, "{saved}");
        let stored = app.tabs[app.active_tab].scene.named_selection("FRAME-SET");
        assert_eq!(
            stored.map(|(_, members)| members),
            Some(handles.iter().map(|hex| handle_of(hex)).collect())
        );
    }

    #[test]
    fn the_load_op_reads_a_set_saved_by_namedsel() {
        let mut app = OpenCADStudio::new_for_test();
        let handles = two_line_handles(&mut app);
        let _ = app.dispatch_command(&format!("NAMEDSEL SAVE FRAME {}", handles[0]));
        let loaded = request(&mut app, json!({"op":"selection_set_load","name":"frame"}));
        assert_eq!(loaded["ok"], true, "{loaded}");
        assert_eq!(loaded["result"]["selected"], 1, "{loaded}");
        assert_eq!(loaded["result"]["name"], "FRAME", "{loaded}");
        let selected: Vec<document::Handle> = app.tabs[app.active_tab]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(handle, _)| handle)
            .collect();
        assert_eq!(selected, [handle_of(&handles[0])]);
    }

    #[test]
    fn the_save_op_is_one_undo_step() {
        let mut app = OpenCADStudio::new_for_test();
        let handles = two_line_handles(&mut app);
        request(
            &mut app,
            json!({"op":"selection_set_save","name":"A","handles":handles}),
        );
        assert!(app.tabs[app.active_tab]
            .scene
            .named_selection("A")
            .is_some());
        assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
        assert!(app.tabs[app.active_tab]
            .scene
            .named_selection("A")
            .is_none());
        assert_eq!(
            app.tabs[app.active_tab].scene.session.document.entities().count(),
            2
        );
    }

    #[test]
    fn the_save_op_refuses_a_bad_name_or_no_objects() {
        let mut app = OpenCADStudio::new_for_test();
        let handles = two_line_handles(&mut app);
        let bad = request(
            &mut app,
            json!({"op":"selection_set_save","name":"A B","handles":handles}),
        );
        assert_eq!(bad["code"], "invalid_value", "{bad}");
        let none = request(
            &mut app,
            json!({"op":"selection_set_save","name":"A","handles":["FFFFF"]}),
        );
        assert_eq!(none["code"], "entity_absent", "{none}");
        assert!(app.tabs[app.active_tab].scene.named_selections().is_empty());
    }

    /// An attributed placement that raises the insertion form has no command
    /// line left to type into, so the form's rows answer through actions.
    #[test]
    fn the_attribute_form_is_answerable_through_actions() {
        use crate::app::insert_attributes_tests::{
            askable, define, park_insert, placed_attributes,
        };
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        define(
            &mut app,
            i,
            "ATTDIA_SCRIPT",
            vec![
                askable("WIDTH", "Width", "100"),
                askable("HEIGHT", "", "20"),
            ],
        );
        park_insert(&mut app, i, "ATTDIA_SCRIPT");
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::InsertAttributes),
            "the placement is parked on the form"
        );

        let missed = request(
            &mut app,
            json!({"op":"action","request_id":"miss","name":"dialog_answer","tag":"DEPTH","value":"9"}),
        );
        assert_eq!(
            missed["ok"], false,
            "a row the form never asked for is refused: {missed}"
        );

        let answered = request(
            &mut app,
            json!({"op":"action","request_id":"answer","name":"dialog_answer","tag":"HEIGHT","value":"48"}),
        );
        assert_eq!(answered["ok"], true, "{answered}");
        let ok = request(
            &mut app,
            json!({"op":"action","request_id":"ok","name":"dialog_ok"}),
        );
        assert_eq!(ok["ok"], true, "{ok}");
        assert_eq!(
            placed_attributes(&app, i, "ATTDIA_SCRIPT"),
            vec![
                ("WIDTH".to_string(), "100".to_string()),
                ("HEIGHT".to_string(), "48".to_string()),
            ],
            "the answered row takes the script's value, the other keeps its default"
        );
    }

    #[test]
    fn a_declined_attribute_form_drops_the_placement() {
        use crate::app::insert_attributes_tests::{
            askable, define, park_insert, placed_attributes,
        };
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        define(&mut app, i, "ATTDIA_SHRUG", vec![askable("TAG1", "", "7")]);
        park_insert(&mut app, i, "ATTDIA_SHRUG");

        let declined = request(
            &mut app,
            json!({"op":"action","request_id":"decline","name":"dialog_cancel"}),
        );
        assert_eq!(declined["ok"], true, "{declined}");
        assert_eq!(app.active_modal, None, "and the form is gone");
        assert!(
            placed_attributes(&app, i, "ATTDIA_SHRUG").is_empty(),
            "a declined form drops the placement"
        );
    }

    #[test]
    fn plot_op_meshes_the_solids_an_open_left_waiting() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let vertices = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
            [0.0, 0.0, 10.0],
            [10.0, 0.0, 10.0],
            [10.0, 10.0, 10.0],
            [0.0, 10.0, 10.0],
        ];
        let faces = [
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![2, 3, 7, 6],
            vec![0, 4, 7, 3],
            vec![1, 2, 6, 5],
        ];
        let body = ocs_solid::model::faceted_solid(&vertices, &faces).expect("box solid");
        let solid = crate::entities::acis_import::painted_body_entity(&body, None, &[], false)
            .expect("box entity");
        let i = app.active_tab;
        let handle = app.tabs[i].scene.session.document.add_entity(solid).expect("added");
        // As an interactive open leaves a heavy solid to the background job.
        app.tabs[i].scene.models.pending_meshes.insert(handle);
        let svg = std::env::temp_dir().join(format!("ocs-plot-waiting-{}.svg", std::process::id()));
        let response = request(&mut app, json!({"op":"plot","path":svg.to_string_lossy()}));
        let _ = std::fs::remove_file(&svg);
        assert_eq!(response["status"], "completed", "{response}");
        assert!(!app.tabs[i].scene.has_pending_meshes(), "meshed before the plot read the meshes");
        assert!(app.tabs[i].scene.models.meshes.contains_key(&handle));
    }

    #[test]
    fn plot_op_model_defaults_to_fit_when_scale_and_fit_are_omitted() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,100"}));
        // A previous non-fit preference must not leak into an API request whose
        // documented default is fit when neither scale nor fit is supplied.
        app.plot_ui.plot_dialog.fit_to_paper = false;
        app.plot_ui.plot_dialog.scale = "1000:1".into();
        let svg = std::env::temp_dir().join(format!("ocs-fit-default-{}.svg", std::process::id()));
        let response = request(&mut app, json!({"op":"plot","path":svg.to_string_lossy()}));
        assert_eq!(response["status"], "completed", "{response}");
        let svg_text = std::fs::read_to_string(&svg).expect("SVG written");
        let document = roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
        let root = document.root_element();
        let view_box = root
            .attribute("viewBox")
            .expect("viewBox")
            .split_whitespace()
            .map(|v| v.parse::<f64>().unwrap())
            .collect::<Vec<_>>();
        let (width, height) = (view_box[2], view_box[3]);
        let mut checked = 0;
        for path in root
            .descendants()
            .filter(|node| node.tag_name().name() == "path")
        {
            let d = path.attribute("d").expect("path data");
            let normalized = d.replace(['M', 'L', 'Z'], " ");
            let coordinates = normalized
                .split_whitespace()
                .map(|v| v.parse::<f64>().expect("numeric path coordinate"))
                .collect::<Vec<_>>();
            for pair in coordinates.chunks_exact(2) {
                assert!(
                    pair[0] >= -0.01 && pair[0] <= width + 0.01,
                    "x={} width={width}",
                    pair[0]
                );
                assert!(
                    pair[1] >= -0.01 && pair[1] <= height + 0.01,
                    "y={} height={height}",
                    pair[1]
                );
                checked += 1;
            }
        }
        assert!(checked > 0);
        let fitted_line = svg_text
            .lines()
            .find(|line| line.starts_with("<path"))
            .expect("fitted line")
            .to_owned();
        let _ = std::fs::remove_file(&svg);

        // An explicit non-fit request must not be replaced by the default.
        app.plot_ui.plot_dialog.fit_to_paper = true;
        app.plot_ui.plot_dialog.scale = "1000:1".into();
        let explicit =
            std::env::temp_dir().join(format!("ocs-fit-explicit-{}.svg", std::process::id()));
        let response = request(
            &mut app,
            json!({"op":"plot","path":explicit.to_string_lossy(),"fit":false}),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let explicit_text = std::fs::read_to_string(&explicit).expect("explicit SVG written");
        let explicit_line = explicit_text
            .lines()
            .find(|line| line.starts_with("<path"))
            .expect("explicit non-fit line");
        assert_ne!(explicit_line, fitted_line);
        let _ = std::fs::remove_file(&explicit);
    }

    /// The plot op enters each sheet as the plot dialog does, so a title
    /// block's `%<\AcVar ctab>%` shows the sheet being plotted.
    #[test]
    fn a_ctab_field_plots_as_its_sheet_name_through_the_plot_op() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        document.add_layout("06").expect("layout 06");
        let host = document
            .add_entity_to_layout(
                document::EntityType::MText(Box::new(document::entities::MText::new())),
                "06",
            )
            .expect("title block text");
        crate::entities::field::set_text_field(
            document,
            host,
            Some((r"\AcVar ctab".into(), vec![])),
            "Model",
        );

        let svg = std::env::temp_dir().join(format!("ocs-ctab-sheet-{}.svg", std::process::id()));
        let response = request(
            &mut app,
            json!({"op":"plot","layout":"06","path":svg.to_string_lossy()}),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let shown = match app.tabs[i].scene.session.document.get_entity(host) {
            Some(document::EntityType::MText(m)) => m.value.clone(),
            other => panic!("expected the MText, got {other:?}"),
        };
        assert_eq!(shown, "06", "the sheet plotted is the CTAB the field reads");
        let _ = std::fs::remove_file(&svg);
    }

    /// `area:"window"` on a named layout. The request's rect is explicit and
    /// must survive the stored page setup load: a layout's own (older or lost)
    /// window may not swallow a field request.
    #[test]
    fn a_window_plot_reaches_a_named_layout() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        assert_eq!(
            request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,100"}))["status"],
            "completed"
        );
        let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
        let _ = app.run_command_line("MSPACE");
        let _ = app.run_command_line("ZOOM EXTENTS");
        let _ = app.run_command_line("PSPACE");

        let svg =
            std::env::temp_dir().join(format!("ocs-layout-window-{}.svg", std::process::id()));
        let response = request(
            &mut app,
            json!({
                "op":"plot",
                "layout":"Layout1",
                "path":svg.to_string_lossy(),
                "area":"window",
                "window":[5,5,290,200]
            }),
        );
        assert_eq!(response["status"], "completed", "{response}");
        assert_eq!(response["result"]["page_sizes"], json!([[297.0, 210.0]]));
        let svg_text = std::fs::read_to_string(&svg).expect("window SVG");
        roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
        let clip = svg_text
            .lines()
            .find(|line| line.contains("clipPath") || line.contains("clip-path"))
            .map(|line| line.trim().to_string())
            .unwrap_or_else(|| panic!("clip from the requested window: {svg_text}"));
        assert!(clip.contains("width=\"285\""), "{clip}");
        assert!(clip.contains("height=\"195\""), "{clip}");
        roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
        assert!(
            svg_text.lines().any(|line| line.starts_with("<path")),
            "the viewport reaches the model content: {svg_text}"
        );
        let _ = std::fs::remove_file(&svg);
    }
    /// A BLOCK_RECORD whose stored `entity_handles` no longer resolve against
    /// the entity table (an import that renumbered handles after the lists
    /// were built) must not silently drop the layout's whole content: the
    /// stored list is a hint, and ownership keeps the real viewports.
    #[test]
    fn a_stale_block_record_list_still_plots_layout_content() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        assert_eq!(
            request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,100"}))["status"],
            "completed"
        );
        let i = app.active_tab;
        let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
        let _ = app.run_command_line("MSPACE");
        let _ = app.run_command_line("ZOOM EXTENTS");
        let _ = app.run_command_line("PSPACE");

        // The healthy layout first: the model content lands in the viewport.
        let healthy = std::env::temp_dir().join(format!(
            "ocs-layout-record-healthy-{}.svg",
            std::process::id()
        ));
        let response = request(
            &mut app,
            json!({"op":"plot","layout":"Layout1","path":healthy.to_string_lossy(),"area":"layout"}),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let healthy_text = std::fs::read_to_string(&healthy).expect("healthy SVG");
        assert!(
            healthy_text.lines().any(|line| line.starts_with("<path")),
            "the healthy viewport must carry model content: {healthy_text}"
        );
        let _ = std::fs::remove_file(&healthy);
        let healthy_paths = healthy_text
            .lines()
            .filter(|line| line.starts_with("<path"))
            .collect::<Vec<_>>();

        // Corrupt the stored list the way the renumbering report observed:
        // non-empty, but resolvable nowhere in the entity table. A create +
        // delete round-trip bumps the paper cache's epoch so the plot reads
        // the corrupted list again; the document content itself is unchanged.
        let scene = &mut app.tabs[i].scene;
        let viewport_owner = scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Viewport(vp) => Some(vp.common.owner_handle),
                _ => None,
            })
            .expect("Layout1 carries a content viewport");
        let record = scene
            .session.document
            .block_records
            .iter_mut()
            .find(|record| record.handle == viewport_owner)
            .expect("the owning block record");
        record.entity_handles = vec![document::Handle::new(404)];
        let bump = request(
            &mut app,
            json!({"op":"entities_create","entities":[{"type":"Point","location":[900,900]}]}),
        );
        assert_eq!(bump["ok"], true, "{bump}");
        let scratch = bump["result"]["handles"][0].as_str().unwrap().to_string();
        let erased = request(
            &mut app,
            json!({"op":"entities_delete","handles":[scratch]}),
        );
        assert_eq!(erased["ok"], true, "{erased}");

        let stale = std::env::temp_dir().join(format!(
            "ocs-layout-record-stale-{}.svg",
            std::process::id()
        ));
        let response = request(
            &mut app,
            json!({"op":"plot","layout":"Layout1","path":stale.to_string_lossy(),"area":"layout"}),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let stale_text = std::fs::read_to_string(&stale).expect("stale SVG");
        let mut stale_paths = stale_text
            .lines()
            .filter(|line| line.starts_with("<path"))
            .collect::<Vec<_>>();
        let mut healthy_paths = healthy_paths;
        healthy_paths.sort();
        stale_paths.sort();
        assert_eq!(
            healthy_paths, stale_paths,
            "the stale record list must not drop the viewport content"
        );
        let _ = std::fs::remove_file(&stale);
    }

    #[test]
    fn panel_ui_automation_edits_and_resets_only_the_form() {
        use ocs_plugin_api::dialog::{DialogControl, PanelDef};

        let mut app = OpenCADStudio::new_for_test();
        // The panel's button runs a drawing command: refused on the start page.
        app.tabs[0].is_start = false;
        let panel_id = "cvifc.ifc_h_properties";
        let panel = PanelDef::new(panel_id, "IFC properties")
            .with_control(DialogControl::Number {
                id: "SegmentLength".into(),
                label: "SegmentLength".into(),
                default: 100.0,
                min: None,
                max: None,
                step: None,
            })
            .with_control(DialogControl::Button {
                id: "apply".into(),
                label: "Apply".into(),
                action: Some("CVI_IFC_PANEL_APPLY".into()),
                align_h: None,
                width: None,
            });
        let mut state = crate::ui::window::plugin_panel::PluginPanelState::from_def(panel);
        state.owner_plugin_id = Some("opencad.civil_ifc".into());
        app.plugin_panels.insert(panel_id.into(), state);
        let before = app.tabs[0].scene.session.document.clone();
        let before_undo = app.tabs[0].history.undo_stack.len();

        let response = request(
            &mut app,
            json!({
                "op": "panel_input",
                "panel_id": panel_id,
                "control_id": "SegmentLength",
                "text": "101.5",
            }),
        );
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(
            app.plugin_panels[panel_id]
                .text_values
                .get("SegmentLength")
                .map(String::as_str),
            Some("101.5"),
        );
        assert_eq!(app.tabs[0].scene.session.document, before);
        assert_eq!(app.tabs[0].history.undo_stack.len(), before_undo);

        let response = request(
            &mut app,
            json!({
                "op": "panel_button",
                "panel_id": panel_id,
                "control_id": "reset",
            }),
        );
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(
            app.plugin_panels[panel_id]
                .text_values
                .get("SegmentLength")
                .map(String::as_str),
            Some("100"),
        );
        assert_eq!(
            app.plugin_panels[panel_id].owner_plugin_id.as_deref(),
            Some("opencad.civil_ifc"),
        );
        let declared_action =
            OpenCADStudio::panel_button_action(&app.plugin_panels[panel_id].def.controls, "apply");
        assert_eq!(declared_action.as_deref(), Some("CVI_IFC_PANEL_APPLY"));
        assert_eq!(app.tabs[0].scene.session.document, before);
        assert_eq!(app.tabs[0].history.undo_stack.len(), before_undo);

        let response = request(
            &mut app,
            json!({
                "op": "panel_button",
                "panel_id": panel_id,
                "control_id": "apply",
            }),
        );
        // The button runs its command; no plugin is loaded here to know it.
        assert_eq!(response["ok"], false, "{response}");
        assert!(response.to_string().contains("CVI_IFC_PANEL_APPLY"), "{response}");
        assert_eq!(app.tabs[0].scene.session.document, before);
        assert_eq!(app.tabs[0].history.undo_stack.len(), before_undo);
    }

    #[test]
    fn script_run_executes_lines_collapses_undo_and_reports_handles() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op": "new"}));
        let steps = |app: &OpenCADStudio| app.tabs[app.active_tab].history.undo_stack.step_labels(None).len();
        let before_undo = steps(&app);
        let entities = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.session.document.entities().count();
        let before_entities = entities(&app);

        let reply = request(
            &mut app,
            json!({
                "op": "script_run",
                "lines": [
                    "; comment line",
                    "LINE 0,0 10,0",
                    "CIRCLE 5,5 2"
                ]
            }),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["result"]["executed_lines"], 2, "{reply}");
        assert_eq!(reply["result"]["created"], 2, "{reply}");
        assert_eq!(reply["result"]["handles"].as_array().unwrap().len(), 2);
        assert_eq!(steps(&app), before_undo + 1, "multi-line script must collapse into one undo step");
        // That step takes back both lines (#5328).
        request(&mut app, json!({"op": "undo"}));
        assert_eq!(entities(&app), before_entities);
        request(&mut app, json!({"op": "redo"}));

        let failed = request(
            &mut app,
            json!({
                "op": "script_run",
                "script": "NONEXISTENT_SCRIPT_CMD\nCIRCLE 20,20 3"
            }),
        );
        assert_eq!(failed["ok"], false, "{failed}");
        assert_eq!(failed["code"], "script_error", "{failed}");
        assert_eq!(failed["executed_lines"], 1, "{failed}");
    }

    #[test]
    fn command_dispatches_registered_commands_with_typed_args_and_handles() {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op": "new"}));

        let circle = request(
            &mut app,
            json!({
                "op": "command",
                "name": "CIRCLE",
                "args": [[5, 5], 3]
            }),
        );
        assert_eq!(circle["ok"], true, "{circle}");
        assert_eq!(circle["result"]["created"], 1, "{circle}");
        let handle_str = circle["result"]["handles"][0].as_str().unwrap().to_string();

        let moved = request(
            &mut app,
            json!({
                "op": "command",
                "name": "MOVE",
                "handles": [handle_str],
                "args": [[0, 0], [10, 0]]
            }),
        );
        assert_eq!(moved["ok"], true, "{moved}");

        let h = document::Handle::new(u64::from_str_radix(&handle_str, 16).unwrap());
        match app.tabs[app.active_tab]
            .scene
            .session
            .document
            .get_entity(h)
            .expect("circle exists")
        {
            document::EntityType::Circle(c) => {
                assert!((c.center.x - 15.0).abs() < 1e-6, "center={:?}", c.center);
                assert!((c.center.y - 5.0).abs() < 1e-6, "center={:?}", c.center);
            }
            other => panic!("expected Circle, got {other:?}"),
        }
    }

    // The Design Center's content is exposed read-only through the control
    // protocol, so a script can discover what the open window lists.
    mod design_center_query_tests {
        use super::*;

        #[test]
        fn design_center_query_reports_the_open_window() {
            let mut app = OpenCADStudio::new_for_test();
            assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
            let absent = request(&mut app, json!({"op":"design_center"}));
            assert_eq!(absent["code"], "no_modal");

            let opened = request(&mut app, json!({"op":"run","cmd":"ADCENTER"}));
            assert_eq!(opened["ok"], true, "{opened}");
            let view = request(&mut app, json!({"op":"design_center"}));
            assert_eq!(view["ok"], true, "{view}");
            assert!(view["sources"].as_array().is_some_and(|sources| !sources.is_empty()));
            assert_eq!(view["kind"], "LAYER");
            assert!(view["items"].as_array().is_some_and(|items| !items.is_empty()));
        }
    }

    // Automation state reports the user-facing command name even when the
    // shared object picker is answering that command's Select objects prompt.
    mod picker_command_name_tests {
        use super::*;
        use super::request;

        #[test]
        fn arraypolar_reports_arraypolar_in_automation_state() {
            let mut app = OpenCADStudio::new_for_test();
            assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
            let started = request(&mut app, json!({"op":"start","cmd":"ARRAYPOLAR"}));
            assert_eq!(started["ok"], true, "{started}");
            let state = request(&mut app, json!({"op":"state"}));
            assert_eq!(
                state["command"]["name"], "ARRAYPOLAR",
                "state must name the command the client started: {state}"
            );
            assert_eq!(
                state["command"]["prompt"], "ARRAYPOLAR  Select objects:",
                "{state}"
            );
        }
    }

    // The bridge sysvar reader exposes the drawing settings the tutorial uses:
    // drafting toggles, unit formats and dimension-style variables.
    mod sysvar_read_tests {
        use super::*;
        use super::request;

        /// OSMODE is the running object snaps, in both directions.
        #[test]
        fn osmode_is_what_the_status_bar_shows() {
            let mut app = OpenCADStudio::new_for_test();
            assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
            app.snapper.enabled = [crate::snap::SnapType::Midpoint].into_iter().collect();
            app.snapper.snap_enabled = true;
            let r = request(&mut app, json!({"op":"sysvar","get":["osmode"]}));
            assert_eq!(r["result"]["values"]["osmode"], 2, "{r}");
            let r = request(&mut app, json!({"op":"sysvar","set":{"osmode":3}}));
            assert_eq!(r["ok"], true, "{r}");
            assert_eq!(app.snapper.enabled.len(), 2, "end and middle points");
        }

        #[test]
        fn tutorial_sysvars_are_readable_through_the_bridge() {
            let mut app = OpenCADStudio::new_for_test();
            assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
            let names = [
                "orthomode", "attdia", "attreq", "attmode", "dimassoc",
                "measurement", "lunits", "luprec", "aunits", "auprec",
                "dimtxt", "dimasz", "dimexo", "dimscale", "psltscale",
            ];
            let r = request(&mut app, json!({"op":"sysvar","get":names}));
            assert_eq!(r["ok"], true, "{r}");
            let values = &r["result"]["values"];
            for name in names {
                assert!(
                    values.get(name).is_some(),
                    "{name} must be readable: {values}"
                );
            }
        }
    }

    // The drafting settings window can be opened directly from the control
    // protocol, as the other modal dialogs can.
    mod drafting_settings_action_tests {
        use super::*;
        use super::request;

        #[test]
        fn drafting_settings_action_opens_the_modal() {
            let mut app = OpenCADStudio::new_for_test();
            assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
            let opened = request(&mut app, json!({"op":"action","name":"drafting_settings"}));
            assert_eq!(opened["ok"], true, "{opened}");
            let state = request(&mut app, json!({"op":"state"}));
            assert_eq!(state["modal"], "DraftingSettings", "{state}");
        }
    }
    // ATTEXT opens the attribute-extraction wizard on an unsaved drawing, where
    // DATAEXTRACTION first asks the operator to save the drawing.
    mod attext_unsaved_tests {
        use super::*;
        use super::request;
        use crate::app::ModalKind;

        #[test]
        fn attext_opens_the_wizard_on_an_unsaved_drawing() {
            let mut app = OpenCADStudio::new_for_test();
            assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
            let started = request(&mut app, json!({"op":"run","cmd":"ATTEXT"}));
            assert_eq!(started["ok"], true, "{started}");
            let state = request(&mut app, json!({"op":"state"}));
            assert_eq!(state["modal"], "DataExtraction", "{state}");
            assert_ne!(app.active_modal, Some(ModalKind::DataExtractionUnsaved));
        }
    }

    // LAYMCUR also uses the shared object picker when nothing is preselected;
    // automation state must name LAYMCUR, not the internal SELECT picker.
    mod laymcur_command_name_tests {
        use super::*;
        use super::request;

        #[test]
        fn laymcur_reports_laymcur_in_automation_state() {
            let mut app = OpenCADStudio::new_for_test();
            assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
            let started = request(&mut app, json!({"op":"start","cmd":"LAYMCUR"}));
            assert_eq!(started["ok"], true, "{started}");
            let state = request(&mut app, json!({"op":"state"}));
            assert_eq!(
                state["command"]["name"], "LAYMCUR",
                "state must name the command the client started: {state}"
            );
        }
    }

    // MSLTSCALE is stored in the drawing's variable dictionary and is readable
    // through the bridge sysvar op, like the other tutorial settings.
    mod msltscale_sysvar_tests {
        use super::*;
        use super::request;

        #[test]
        fn msltscale_is_readable_and_reflects_the_drawing_value() {
            let mut app = OpenCADStudio::new_for_test();
            assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
            let r = request(&mut app, json!({"op":"sysvar","get":["msltscale"]}));
            assert_eq!(r["ok"], true, "{r}");
            let value = &r["result"]["values"]["msltscale"];
            assert!(value == 0 || value == 1, "unexpected MSLTSCALE: {value}");
        }
    }
}
