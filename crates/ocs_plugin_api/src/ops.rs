//! Host operations: the generic op frames, their caps and codec checks
//! (API v47, additive).
//!
//! A plugin runs a host operation on the host's resident data with one
//! [`crate::ipc::protocol::PluginRequest::OpInvoke`] carrying an
//! [`OpRequest`]; the host answers with one
//! [`crate::ipc::protocol::PluginResponse::OpResult`] carrying an
//! [`OpResponse`]. Every later entry of the op catalog rides these two frames,
//! so a new op family never adds wire variants; it adds registry entries.
//!
//! Boundary rules these frames follow:
//!
//! - **Shape.** The frames carry op ids, item ids, JSON text and verdicts
//!   only. No document entity, geometry or record type appears in them (B1).
//! - **Caps.** An item's `args_json`, `summary_json` and every text are
//!   bounded. The client checks a request before sending it, and the host
//!   checks the size of a request when it arrives and of a response before
//!   sending it (B2). [`decode_op_request`] and [`decode_op_response`] show
//!   the byte check on its own; the host's receive path decodes a whole
//!   plugin message first, up to the transport limit, and checks the op frame
//!   after that.
//! - **No raw records.** Arguments and summaries are JSON text, never record
//!   types (B5). An op over document data parses the text against its schema;
//!   no such op exists yet (it arrives with stage S03).
//!
//! Arguments and summaries travel as JSON *text*, not as a generic value
//! type: the IPC frames are bincode, which cannot read a self-describing value.
//! An op over document data will parse the text against its schema, the way
//! the host reads the JSON schemas of plugin tools (API v25).
//!
//! What exists today: the catalog read `ops.catalog@1`, which needs no host
//! state; the kind-catalog read
//! `entity.describe@1`, which the host answers from its kind registry
//! (stage S03a); the bounded value reads `entity.get@1`, `entity.page@1`
//! and `entity.resolve@1` (stage S03b), which the host answers from resident
//! document data under each op's caps; the kind listing `entity.list@1`
//! (stage S03d), which answers the objects of one kind in bounded pages;
//! the mutating op
//! `entity.create@1` (stage S05a), which the host serves through its own
//! creation functions; and the mutating ops `entity.update@1` and
//! `entity.delete@1` (stage S05b), which change and remove the served kinds
//! through the host's own change and removal functions. The undo fields are
//! part of the frame: a read refuses
//! them, and a mutating request that applied an item names one undo step in
//! the response — its own step (`mode: Auto`), or the open undo group's
//! single step (`mode: JoinExisting`, or `Auto` while the plugin's group is
//! open), which lands when the plugin ends the group. The host holds one
//! open undo group per drawing tab and binds it to the plugin that opened
//! it; teardown closes the group when the plugin's command ends, is
//! cancelled, hits its deadline, or its process goes away.

use serde::{Deserialize, Serialize};

/// Most items one op request may carry.
pub const MAX_OP_ITEMS: usize = 256;

/// Most bytes of one encoded op request frame.
pub const MAX_OP_REQUEST_BYTES: usize = 256 * 1024;

/// Most bytes of one encoded op response frame.
pub const MAX_OP_RESPONSE_BYTES: usize = 1024 * 1024;

/// Most bytes of JSON text in one item's arguments or summary.
pub const MAX_OP_JSON_BYTES: usize = 64 * 1024;

/// Most characters of an op id.
pub const MAX_OP_ID_LEN: usize = 128;

/// Most characters of plugin-supplied text in a frame (undo label, code,
/// message, path).
pub const MAX_OP_TEXT_LEN: usize = 200;

/// The read op that lists the host's op catalog.
pub const OP_CATALOG: &str = "ops.catalog@1";

/// The read op that answers one kind's field catalog (stage S03a). Each item
/// names one kind; the host answers with that kind's catalog as the item's
/// summary JSON text, at most [`MAX_OP_JSON_BYTES`] bytes — the 64 KiB the
/// boundary caps a kind's catalog at. The host serves it from its kind
/// registry through [`check_registry_rules`]; the stateless builtin invoker
/// lists the op but does not answer it.
pub const OP_DESCRIBE: &str = "entity.describe@1";

/// The read op that answers the values at named field paths of one object
/// (stage S03b). Each item names a handle and 1..=[`MAX_GET_PATHS`] JSON
/// pointer paths the kind's catalog lists, optionally the drawing revision
/// it expects; the host answers with the values at those paths and the
/// drawing's revision. A path the catalog does not list is refused per item
/// with a field error naming the path.
pub const OP_GET: &str = "entity.get@1";

/// The read op that pages the child rows of one object's collection (stage
/// S03b). Each item names a handle, a collection path the kind's catalog
/// lists as a sequence, a range with a limit (at most
/// [`PAGE_MAX_LIMIT`] rows) and optionally bound filters on one field and
/// the expected drawing revision. The answer carries the rows in the
/// object's natural order and a cursor that binds the drawing revision and
/// a position; a page asked with another revision is refused. The cursor's
/// checksum is not a secret: a plugin can construct a valid cursor, and
/// with it can at most start the same page at another position, within the
/// same limits.
pub const OP_PAGE: &str = "entity.page@1";

/// The read op that answers handles with their kind (stage S03b). Each item
/// names 1..=[`MAX_RESOLVE_HANDLES`] handles; the host answers, per handle
/// and in request order, the registered kind id or `unknown`, with the
/// drawing's revision.
pub const OP_RESOLVE: &str = "entity.resolve@1";

/// The read op that answers count, minimum, maximum and sum over one
/// child-row collection (stage S03c). Each item names a handle, a
/// collection path the kind's catalog lists as a sequence, a numeric field
/// of the rows or the text `count`, and optionally the bound filters and
/// the expected drawing revision `entity.page@1` takes. The whole
/// collection is examined within the op's scan cap; a collection over the
/// cap is refused per item with a reason and no partial numbers. The sum
/// is a plain double-by-double addition in row order; a value that is not
/// finite makes the result `null`.
pub const OP_AGGREGATE: &str = "entity.aggregate@1";

/// The read op that answers the objects that depend on one object (stage
/// S03c). Each item names a handle of a registered kind and optionally the
/// expected drawing revision; the answer lists at most
/// [`MAX_SUMMARY_ENTRIES`] dependents, each with its kind and handle,
/// with the true total and a truncation flag. The first version knows the
/// dependencies of the alignment kind only: the profiles that name the
/// alignment and the offset alignments whose parent it is. For the other
/// kinds, and for the surface profiles that name a surface, no dependency
/// is known today, so the list is empty and the total is 0 — both when
/// nothing depends on the object and when the kind is not covered. The
/// cost: one item scans every entity of the drawing once, so one request
/// with many items runs that scan once per item, until read limits per
/// plugin arrive. The delete stage (S05) consumes the same list.
pub const OP_DEPENDENTS: &str = "entity.dependents@1";

/// The mutating op that creates civil objects (stage S05a). Each item names
/// one registered kind the host creates and carries `params` whose every
/// key is a field of the kind's catalog that the catalog marks writable, in
/// the form `entity.get@1` returns the value; the host answers with the
/// created object's handle, kind and the drawing's revision. What this
/// version creates, and how a request is applied:
///
/// - **Kinds.** The COGO point (`cogo_point`: number, position with its
///   elevation, description), the point group (`point_group`: name,
///   description, the member point numbers — the numbers must exist in the
///   drawing) and the TIN surface (`tin_surface`: name, which no other
///   surface of the drawing may carry). An alignment or a profile cannot be
///   created: their creation needs geometry data the catalog does not list.
///   `from_entity` is refused: no creation function of this version takes
///   an existing object's handle.
/// - **Applied as a whole.** The request is applied entirely or not at all:
///   every item is validated first, and when any item is refused nothing is
///   created (each refused item carries its own reason; each valid one a
///   note that the request was refused because another item failed). When a
///   creation fails while the request is being applied, the undo group the
///   request opened is undone and every item is answered with that reason.
/// - **One undo step.** A request must carry undo settings with a label
///   that is not empty. With `mode: Auto` and no undo group open, a request
///   that creates anything opens exactly one step named by the label; a
///   request whose items are all refused creates nothing and opens none.
///   With `mode: JoinExisting`, or with `Auto` while the plugin's undo
///   group is open, a request that creates anything joins the plugin's open
///   group instead of opening a step of its own: its creations land in the
///   group's single step, which closes when the plugin ends the group — and
///   also when teardown closes it (the plugin's command ended, was
///   cancelled, hit its deadline, or its process went away) — and the
///   answer's `undo_step` names that group's step when the group lands one.
///   The host holds one open undo group per drawing tab and binds it to the
///   plugin that opened it. `JoinExisting` without an open group, or with a
///   group another plugin owns, is refused with `NoOpenGroup`. A group
///   stays bound to the document of the tab it was opened on. (A gradient
///   operation for alignments does not exist: the host has no function that
///   changes an existing profile's grade points.)
/// - **Rights.** A plugin may create a kind only when its declarations list
///   the capability `entity.write.<kind>@1` under `capabilities`; the host
///   checks this against the authenticated calling plugin's identity,
///   which [`crate::host::HostApi::op_invoke_for_plugin`] carries.
/// - **Host-assigned fields.** The host assigns handles; a params key
///   naming a handle or owner path is refused with `HostAssignedField`.
/// - **Per-item scans.** The existence checks (a member point number, a
///   group or surface name in use, a point number already taken) decode
///   what they check once per item.
///
/// The host serves the op from its kind registry; the stateless builtin
/// invoker lists it but does not serve it.
pub const OP_CREATE: &str = "entity.create@1";

/// Most `set` writes one `entity.update@1` request may carry in total,
/// across all of its items (the boundary's nested-write cap).
pub const MAX_UPDATE_WRITES: usize = 256;

/// The mutating op that changes civil objects (stage S05b). Each item names
/// one object (`ref`, hexadecimal handle text), the drawing revision it
/// expects (`expected_rev`, required — a mismatch refuses the item with
/// `Conflict` naming both revisions), and `writes`: a list of
/// `{"op":"set","path","value"}`. Only `set` is served; a `remove` or
/// unknown op refuses the item. Every path must be a `/civil` field of the
/// kind's catalog that the catalog marks writable, and every value must come
/// in the form `entity.get@1` returns it (a `null` clears an optional text).
/// What this version changes, and how a request is applied:
///
/// - **Kinds and fields.** A COGO point (`cogo_point`): number (the host's
///   change function renumbers a point; a number another point already has
///   is refused), position with its elevation, description and name text —
///   the host's change function refuses a name that is blank, so the op
///   refuses text of only spaces, and keeps the text it is sent as it is.
///   A point group (`point_group`): name (the host's setter refuses only
///   the empty name — the op does the same — and compares names in any
///   case), description and the member point numbers (which must exist in
///   the drawing after the earlier items of the request; the setter
///   rewrites the group's query as the explicit member list, and the
///   automatic group `_All Points` is refused). A renumber removes the old
///   number from the point groups that list it — the host's writer
///   re-resolves their member lists — and is refused when it would leave a
///   group without members. A change is served for
///   these two kinds only: an alignment or a profile is refused with
///   `NotWritable` — the kind is read-only in this version — and a TIN
///   surface, a kind the host creates but changes through no function of
///   this version, with `NotServedByUpdate`.
/// - **Applied as a whole, or best-effort where asked.** The request is
///   all-or-nothing per request unless it asks `apply: "best_effort"`
///   (allowed for this op only among the write ops: it serves imports and
///   bulk edits of existing objects; create and delete are atomic): then
///   items that pass validation are applied and items that fail are
///   refused, each with its own reason, in one undo step for the applied
///   items. An item is judged in request order against the drawing
///   as the earlier items that apply leave it, so no item of the request
///   can damage another's checks: a member list may name no number an
///   earlier applied item removes or renumbers away, and no member list or
///   cascade may leave a group without members. Two items that touch the
///   same object or claim the same name or number are refused at
///   validation with a per-item reason, so a validated item cannot fail
///   while it is applied, and what was validated is what the apply writes.
///   A request whose items are all refused (all-or-nothing) or none of
///   whose items applies (best-effort) changes nothing, opens no step and
///   reports none. When a write fails anyway, the items that applied keep
///   their changes and every later item is answered with that reason — the
///   best-effort contract; in the all-or-nothing flow a request that owns
///   its undo group is rolled back instead, and a request that joined an
///   open group cannot roll back without undoing the whole gesture, so it
///   keeps the applied prefix too. In both flows there is no rollback
///   inside a gesture: when a request inside a joined gesture, or a
///   best-effort request, fails while it is applied, the items applied
///   before it stay inside the gesture and the rest is refused. The writes
///   of one item are applied together.
/// - **One undo step.** A request must carry undo settings with a label
///   that is not empty. With `mode: Auto` and no undo group open, a request
///   that changes anything opens exactly one step named by the label; a
///   request whose items apply but change nothing — every write equal to
///   the value the object already carries — opens no step and reports
///   none. With `mode: JoinExisting`, or with `Auto` while the plugin's
///   undo group is open, a request that applies an item joins the plugin's
///   open group instead of opening a step of its own: its changes land in
///   the group's single step, which closes when the plugin ends the group —
///   and also when teardown closes it — and the answer's `undo_step` names
///   that group's step when the group lands one (the host's history decides
///   whether it does, the same comparison the landing makes). The host
///   holds one open undo group per drawing tab and binds it to the plugin
///   that opened it. `JoinExisting` without an open group, or with a group
///   another plugin owns, is refused with `NoOpenGroup`. A group stays
///   bound to the document of the tab it was opened on. (A gradient
///   operation for alignments does not exist: the host has no function that
///   changes an existing profile's grade points.)
/// - **Rights.** The same capability as the create op:
///   `entity.write.<kind>@1` in the calling plugin's declarations, checked
///   against its authenticated identity.
/// - **Host-assigned fields.** A write path naming a handle or owner path is
///   refused with `HostAssignedField`.
pub const OP_UPDATE: &str = "entity.update@1";

/// The mutating op that removes civil objects (stage S05b). Each item names
/// one object (`ref`, hexadecimal handle text) and the drawing revision it
/// expects (`expected_rev`, required — a mismatch refuses the item with
/// `Conflict` naming both revisions). What this version removes, and how a
/// request is applied:
///
/// - **Kinds.** Only a COGO point (`cogo_point`) is removed, through the
///   host's own removal function. No delete is served for a point group, an
///   alignment, a profile or a TIN surface in this version.
/// - **Groups that list the point.** Before a point is removed, the host
///   checks the named point groups whose member list carries its number, a
///   scan under the shared cap of [`MAX_ROWS_EXAMINED`] rows (a scan past
///   the cap refuses the item with `ScanCapExceeded`). When one lists it,
///   the item is refused with `HasDependents`, naming the first groups and
///   stating the true count — unless the item asks `cascade: true`, in
///   which case the point is removed from those groups with the host's own
///   point-group setter in the same undo step. When that setter cannot
///   rewrite a group's member list (a group that would be left empty, for
///   one), the cascade is refused with a reason; the automatic group
///   `_All Points` never blocks a delete, because the removal function
///   rewrites its record itself. The answer reports the removed point's
///   number and the groups it was removed from.
/// - **Checked live, not deferred.** The plan's token that would keep the
///   group check safe against changes between the check and the removal is
///   a later decision; this version checks live inside the request — the
///   item names the drawing revision it expects, and the check and the
///   removal run in the same operation on the same tab, so nothing but the
///   request itself can change the drawing between them.
/// - **Applied as a whole.** As for [`OP_UPDATE`], but all-or-nothing per
///   request: the plan lists deleting as atomic, so a best-effort request
///   is refused with `BestEffortNotAllowed`. Every item is validated
///   first, and when any item is refused nothing is removed. Two items
///   naming the same `ref` are refused at validation; a request whose
///   items are all refused removes nothing, opens no step and reports
///   none.
/// - **One undo step, joining, rights.** As for [`OP_UPDATE`]: undo
///   settings with a label that is not empty; `mode: Auto` opens one
///   labeled step when the request changes anything and none when it
///   changes nothing; `mode: JoinExisting`, or `Auto` while the plugin's
///   undo group is open, joins that group (the answer's `undo_step` names
///   the group's step when the group lands one; `JoinExisting` without an
///   open group, or with a group another plugin owns, is refused with
///   `NoOpenGroup`; there is no rollback inside a joined gesture — the
///   items applied before a failure stay inside the gesture and the rest
///   is refused); and the caller's declarations must list
///   `entity.write.<kind>@1`. (A gradient operation for alignments does
///   not exist: the host has no function that changes an existing profile's
///   grade points.)
pub const OP_DELETE: &str = "entity.delete@1";

/// The read op that answers the objects of one kind (stage S03d). Each item
/// names one registered kind id and optionally a range with a cursor and a
/// limit (1..=[`PAGE_MAX_LIMIT`] rows, [`PAGE_DEFAULT_LIMIT`] when the
/// range names none) and the expected drawing revision. The answer carries
/// at most one page of the kind's objects, each with its handle and kind,
/// in the document's natural order, plus the true total of objects of the
/// kind, a flag that says whether rows remain past the page, and the
/// drawing's revision. There is no offset argument: the next page comes
/// from the answer's cursor alone, in the form `entity.page@1` serves,
/// bound to the kind and the drawing revision — a cursor of another
/// revision or kind is refused with `Conflict`. The point-group kind's
/// list includes the drawing's automatic group `_All Points` with the
/// named groups. The order of the list is the order in which the host
/// keeps the objects in memory, which may change between two runs of the
/// host, so a plugin should not rely on it across restarts or across a
/// cursor from an earlier session. One item scans the drawing
/// for the kind's objects, so the scan counts against the op's scan cap
/// ([`MAX_ROWS_EXAMINED`]).
pub const OP_LIST: &str = "entity.list@1";

/// Most entries one summary list carries. A longer result reports the true
/// total with `truncated: true` — never silently shortened (the boundary's
/// summary-list cap; `entity.resolve@1` is the named exception that
/// rejects instead). Today only `entity.dependents@1` truncates, and its
/// list is empty with a total of 0 both when nothing depends on the object
/// and when the host knows no dependency of the object's kind (every kind
/// but the alignment, and a surface's profiles).
pub const MAX_SUMMARY_ENTRIES: usize = 64;

/// Most rows one read may examine (the scan cap). Declared per read op in
/// [`OpDescriptor::max_rows_examined`]; the host refuses a read whose page
/// would have to examine more rows, with a reason and no partial page.
pub const MAX_ROWS_EXAMINED: u32 = 100_000;

/// Most handles one `entity.resolve@1` item may carry. A larger request is
/// rejected, never truncated (the summary-list exception the boundary names).
pub const MAX_RESOLVE_HANDLES: usize = 256;

/// Most field paths one `entity.get@1` item may carry.
pub const MAX_GET_PATHS: usize = 64;

/// Most rows one `entity.page@1` page serves.
pub const PAGE_MAX_LIMIT: u32 = 200;

/// The rows one `entity.page@1` page serves when its range names none.
pub const PAGE_DEFAULT_LIMIT: u32 = 50;

/// What a host operation does to the document. The registry decides this for
/// every op; a request never carries it, so a plugin cannot call a write a
/// read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpEffect {
    /// Reads resident data; changes nothing and never opens an undo step.
    Read,
    /// Writes resident data.
    Mutate,
    /// Stages a provisional overlay that is never persisted and never enters
    /// the undo stack.
    Stage,
    /// Drives a session control such as playback; never persisted.
    Control,
}

impl OpEffect {
    /// Whether a request for an op with this effect may carry undo settings.
    pub fn accepts_undo(self) -> bool {
        matches!(self, OpEffect::Mutate)
    }
}

/// How a request's items are applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpApply {
    /// Every item is applied or none is (the default).
    AllOrNothing,
    /// Valid items are applied and invalid ones reported; accepted only for
    /// ops that declare it — the ops over existing objects,
    /// `entity.update@1` and `entity.delete@1`, which serve imports and
    /// bulk edits.
    BestEffort,
}

/// Where an applied mutating request's undo step goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpUndoMode {
    /// One labeled undo step for this request. While the calling plugin has
    /// an undo group open, `Auto` behaves like [`OpUndoMode::JoinExisting`]
    /// (the host holds one open group per drawing tab and binds it to the
    /// plugin that opened it), so a request never splits a gesture into two
    /// steps.
    Auto,
    /// Add to the undo group this plugin has open; no second step is
    /// created. Without an open group the request is refused with
    /// `NoOpenGroup`. The answer's `undo_step` names the group's single
    /// step when the group lands one; the step lands when the plugin ends
    /// the group, and teardown closes it when the plugin's command ends, is
    /// cancelled, hits its deadline, or its process goes away.
    JoinExisting,
}

/// Undo settings of a mutating request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpUndo {
    pub label: String,
    pub mode: OpUndoMode,
}

/// One addressed item of an op request: the JSON text of its arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpItem {
    pub item_id: u32,
    pub args_json: String,
}

/// An op request (plugin -> host).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpRequest {
    pub request_id: u64,
    /// Op id of the form `family.name@major`.
    pub op_id: String,
    /// Present only for mutating ops.
    pub undo: Option<OpUndo>,
    /// Requests are all-or-nothing unless this says otherwise.
    pub apply: OpApply,
    /// One or more items, at most [`MAX_OP_ITEMS`].
    pub items: Vec<OpItem>,
}

/// A field-level reason inside a rejection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpFieldError {
    pub path: String,
    pub code: String,
    pub message: String,
}

/// The host's verdict on one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpItemOutcome {
    /// Applied; `summary_json` is the JSON text of the op's summary schema.
    Applied { summary_json: String },
    /// Not applied. Nothing of this item was written.
    Rejected {
        code: String,
        message: String,
        field_errors: Vec<OpFieldError>,
    },
}

/// The verdict on one item, in request order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpItemResult {
    pub item_id: u32,
    pub outcome: OpItemOutcome,
}

/// The undo step a request created.
///
/// `step_id` is a counter of the host process: it increases by one per step
/// the host's operations open, so a plugin can tell the steps of one run of
/// the host apart and order them. It is not stable across restarts of the
/// host, and it is not the identifier of any host-internal undo record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpUndoStep {
    pub step_id: u64,
    pub label: String,
}

/// An op response (host -> plugin).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpResponse {
    pub request_id: u64,
    /// Exactly one entry per request item, when every item was judged.
    pub results: Vec<OpItemResult>,
    /// Present only when the request applied at least one item.
    pub undo_step: Option<OpUndoStep>,
}

/// `text` cut to [`MAX_OP_TEXT_LEN`] characters, for text a host reports
/// inside a frame.
pub fn clip_text(text: &str) -> String {
    text.chars().take(MAX_OP_TEXT_LEN).collect()
}

/// Why a frame was refused before any op ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpFrameError {
    /// No op id, or an id longer than [`MAX_OP_ID_LEN`].
    InvalidOpId,
    /// No item, or more than [`MAX_OP_ITEMS`].
    ItemCount(usize),
    /// A text field exceeds [`MAX_OP_TEXT_LEN`]; names the field.
    TextTooLong(&'static str),
    /// An item's JSON text exceeds [`MAX_OP_JSON_BYTES`].
    JsonTooLarge { item_id: u32, bytes: usize },
    /// Duplicate `item_id` values.
    DuplicateItemId(u32),
    /// The encoded request exceeds [`MAX_OP_REQUEST_BYTES`].
    RequestTooLarge(usize),
    /// A rejected item carries more than [`MAX_OP_FIELD_ERRORS`] field errors.
    TooManyFieldErrors(usize),
    /// The encoded response exceeds [`MAX_OP_RESPONSE_BYTES`].
    ResponseTooLarge(usize),
    /// Undo settings were given for an op that does not mutate.
    UndoNotAllowed,
    /// A best-effort request for an op that is all-or-nothing only.
    BestEffortNotAllowed,
    /// The bytes are not an op frame.
    Decode(String),
}

impl std::fmt::Display for OpFrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpFrameError::InvalidOpId => write!(f, "op id is empty or too long"),
            OpFrameError::ItemCount(n) => {
                write!(
                    f,
                    "an op request carries 1 to {MAX_OP_ITEMS} items, not {n}"
                )
            }
            OpFrameError::TextTooLong(field) => {
                write!(f, "{field} is longer than {MAX_OP_TEXT_LEN} characters")
            }
            OpFrameError::JsonTooLarge { item_id, bytes } => write!(
                f,
                "item {item_id} arguments are {bytes} bytes, more than {MAX_OP_JSON_BYTES}"
            ),
            OpFrameError::DuplicateItemId(id) => write!(f, "item id {id} appears twice"),
            OpFrameError::RequestTooLarge(bytes) => write!(
                f,
                "op request is {bytes} bytes, more than {MAX_OP_REQUEST_BYTES}"
            ),
            OpFrameError::TooManyFieldErrors(count) => write!(
                f,
                "a rejected item carries at most {MAX_OP_FIELD_ERRORS} field errors, not {count}"
            ),
            OpFrameError::ResponseTooLarge(bytes) => write!(
                f,
                "op response is {bytes} bytes, more than {MAX_OP_RESPONSE_BYTES}"
            ),
            OpFrameError::UndoNotAllowed => {
                write!(f, "undo settings are accepted only for mutating ops")
            }
            OpFrameError::BestEffortNotAllowed => {
                write!(f, "this op applies all of its items or none")
            }
            OpFrameError::Decode(e) => write!(f, "not an op frame: {e}"),
        }
    }
}

impl std::error::Error for OpFrameError {}

fn text_ok(text: &str) -> bool {
    text.chars().count() <= MAX_OP_TEXT_LEN
}

impl OpRequest {
    /// A one-item request without undo settings, all-or-nothing.
    pub fn new(request_id: u64, op_id: impl Into<String>, item_id: u32, args_json: String) -> Self {
        Self {
            request_id,
            op_id: op_id.into(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem { item_id, args_json }],
        }
    }

    /// A request refused with one reason; nothing was run. The answer names
    /// the first [`MAX_OP_ITEMS`] items, so a frame that carried too many
    /// items is refused without an answer that repeats the excess.
    pub fn error_response(&self, code: &str, message: &str) -> OpResponse {
        let outcome = OpItemOutcome::Rejected {
            code: clip_text(code),
            message: clip_text(message),
            field_errors: Vec::new(),
        };
        OpResponse {
            request_id: self.request_id,
            results: self
                .items
                .iter()
                .take(MAX_OP_ITEMS)
                .map(|item| OpItemResult {
                    item_id: item.item_id,
                    outcome: outcome.clone(),
                })
                .collect(),
            undo_step: None,
        }
    }

    /// Checks the frame against the caps that need no op registry: op id,
    /// item count, text lengths, JSON sizes and unique item ids.
    pub fn check_shape(&self) -> Result<(), OpFrameError> {
        let mut seen = std::collections::HashSet::new();
        if self.op_id.is_empty() || self.op_id.chars().count() > MAX_OP_ID_LEN {
            return Err(OpFrameError::InvalidOpId);
        }
        if self.items.is_empty() || self.items.len() > MAX_OP_ITEMS {
            return Err(OpFrameError::ItemCount(self.items.len()));
        }
        if let Some(undo) = &self.undo {
            if !text_ok(&undo.label) {
                return Err(OpFrameError::TextTooLong("undo label"));
            }
        }
        for item in &self.items {
            if !seen.insert(item.item_id) {
                return Err(OpFrameError::DuplicateItemId(item.item_id));
            }
            if item.args_json.len() > MAX_OP_JSON_BYTES {
                return Err(OpFrameError::JsonTooLarge {
                    item_id: item.item_id,
                    bytes: item.args_json.len(),
                });
            }
        }
        Ok(())
    }
}

impl OpResponse {
    /// Checks the response against its caps: text lengths, JSON sizes and
    /// bounded lists. A response that fails this check is not sent.
    pub fn check_shape(&self) -> Result<(), OpFrameError> {
        if self.results.len() > MAX_OP_ITEMS {
            return Err(OpFrameError::ItemCount(self.results.len()));
        }
        if let Some(step) = &self.undo_step {
            if !text_ok(&step.label) {
                return Err(OpFrameError::TextTooLong("undo label"));
            }
        }
        for result in &self.results {
            match &result.outcome {
                OpItemOutcome::Applied { summary_json } => {
                    if summary_json.len() > MAX_OP_JSON_BYTES {
                        return Err(OpFrameError::JsonTooLarge {
                            item_id: result.item_id,
                            bytes: summary_json.len(),
                        });
                    }
                }
                OpItemOutcome::Rejected {
                    code,
                    message,
                    field_errors,
                } => {
                    if !text_ok(code) {
                        return Err(OpFrameError::TextTooLong("rejection code"));
                    }
                    if !text_ok(message) {
                        return Err(OpFrameError::TextTooLong("rejection message"));
                    }
                    if field_errors.len() > MAX_OP_FIELD_ERRORS {
                        return Err(OpFrameError::TooManyFieldErrors(field_errors.len()));
                    }
                    for error in field_errors {
                        if !text_ok(&error.path)
                            || !text_ok(&error.code)
                            || !text_ok(&error.message)
                        {
                            return Err(OpFrameError::TextTooLong("field error"));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn decode_bytes<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    cap: usize,
    too_large: fn(usize) -> OpFrameError,
) -> Result<T, OpFrameError> {
    // The size check comes first, so nothing below ever handles more than
    // `cap` bytes. bincode reads a string only after checking that the
    // claimed length fits in the remaining input, so an oversized length
    // prefix is an error and never an allocation.
    if bytes.len() > cap {
        return Err(too_large(bytes.len()));
    }
    let value: T = bincode::deserialize(bytes).map_err(|e| OpFrameError::Decode(e.to_string()))?;
    Ok(value)
}

/// The encoded size of a request, after its shape check; a request above
/// [`MAX_OP_REQUEST_BYTES`] is refused. The host checks this when a request
/// arrives, because the transport accepts messages far larger than a frame
/// and decodes a whole message before this can run.
pub fn request_size(request: &OpRequest) -> Result<usize, OpFrameError> {
    request.check_shape()?;
    let bytes = bincode::serialize(request).map_err(|e| OpFrameError::Decode(e.to_string()))?;
    if bytes.len() > MAX_OP_REQUEST_BYTES {
        return Err(OpFrameError::RequestTooLarge(bytes.len()));
    }
    Ok(bytes.len())
}

/// Encodes an op request after checking it, refusing a frame above
/// [`MAX_OP_REQUEST_BYTES`].
pub fn encode_op_request(request: &OpRequest) -> Result<Vec<u8>, OpFrameError> {
    request_size(request)?;
    bincode::serialize(request).map_err(|e| OpFrameError::Decode(e.to_string()))
}

/// Decodes an op request, refusing bytes above [`MAX_OP_REQUEST_BYTES`] and
/// a frame that breaks the shape rules.
pub fn decode_op_request(bytes: &[u8]) -> Result<OpRequest, OpFrameError> {
    let request: OpRequest =
        decode_bytes(bytes, MAX_OP_REQUEST_BYTES, OpFrameError::RequestTooLarge)?;
    request.check_shape()?;
    Ok(request)
}

/// Encodes an op response after checking it, refusing a frame above
/// [`MAX_OP_RESPONSE_BYTES`].
pub fn encode_op_response(response: &OpResponse) -> Result<Vec<u8>, OpFrameError> {
    response.check_shape()?;
    let bytes = bincode::serialize(response).map_err(|e| OpFrameError::Decode(e.to_string()))?;
    if bytes.len() > MAX_OP_RESPONSE_BYTES {
        return Err(OpFrameError::ResponseTooLarge(bytes.len()));
    }
    Ok(bytes)
}

/// Decodes an op response, refusing bytes above [`MAX_OP_RESPONSE_BYTES`] and
/// a frame that breaks the shape rules.
pub fn decode_op_response(bytes: &[u8]) -> Result<OpResponse, OpFrameError> {
    let response: OpResponse =
        decode_bytes(bytes, MAX_OP_RESPONSE_BYTES, OpFrameError::ResponseTooLarge)?;
    response.check_shape()?;
    Ok(response)
}

/// Most field errors one rejected item may carry.
pub const MAX_OP_FIELD_ERRORS: usize = 64;

/// One entry of the op catalog: what an op is and the caps it accepts. An op
/// may be tighter than the frame caps, never looser. A descriptor is host
/// data; it is not a wire type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpDescriptor {
    pub op_id: &'static str,
    pub effect: OpEffect,
    /// Whether a request may ask for best-effort application.
    pub best_effort: bool,
    /// Items per request, at most [`MAX_OP_ITEMS`].
    pub max_items: u32,
    /// JSON text per item, at most [`MAX_OP_JSON_BYTES`].
    pub max_item_json_bytes: u32,
    /// Encoded bytes per request, at most [`MAX_OP_REQUEST_BYTES`].
    pub max_request_bytes: u32,
    /// Encoded bytes per response, at most [`MAX_OP_RESPONSE_BYTES`].
    pub max_response_bytes: u32,
    /// Rows a read may examine; `None` for an op that reads no document data.
    pub max_rows_examined: Option<u32>,
}

impl OpDescriptor {
    /// Checks a request against this op's caps, before anything runs.
    pub fn check_request(&self, request: &OpRequest) -> Result<(), OpFrameError> {
        if request.items.len() > self.max_items as usize {
            return Err(OpFrameError::ItemCount(request.items.len()));
        }
        for item in &request.items {
            if item.args_json.len() > self.max_item_json_bytes as usize {
                return Err(OpFrameError::JsonTooLarge {
                    item_id: item.item_id,
                    bytes: item.args_json.len(),
                });
            }
        }
        match request_size(request) {
            Ok(size) if size > self.max_request_bytes as usize => {
                Err(OpFrameError::RequestTooLarge(size))
            }
            other => other.map(|_| ()),
        }
    }

    /// The catalog entry of this op, as the catalog read reports it.
    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "op_id": self.op_id,
            "effect": format!("{:?}", self.effect),
            "best_effort": self.best_effort,
            "max_items": self.max_items,
            "max_item_json_bytes": self.max_item_json_bytes,
            "max_request_bytes": self.max_request_bytes,
            "max_response_bytes": self.max_response_bytes,
            "max_rows_examined": self.max_rows_examined,
        })
    }
}

/// The ops every host serves: the catalog read, the kind-catalog read, the
/// three bounded reads, the aggregate and dependents reads, the kind
/// listing read, and the create, update and delete ops.
/// `OP_CATALOG` is answered statelessly by [`invoke_builtin`]; the document-
/// data ops are served by the host's kind registry and reads, which apply
/// the same registry rules through [`check_registry_rules`]. The reads
/// declare the shared scan cap ([`MAX_ROWS_EXAMINED`]); the catalog reads
/// are host metadata and read no document rows, so they declare none; the
/// delete op declares the same cap for the scan of the point groups that
/// list a point, which it runs before a removal, and the update op
/// declares none — its checks scan the point database and the point-group
/// records they compare names and member numbers against.
pub fn builtin_ops() -> &'static [OpDescriptor] {
    &[
        OpDescriptor {
            op_id: OP_CATALOG,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: OP_DESCRIBE,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: OP_GET,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: Some(MAX_ROWS_EXAMINED),
        },
        OpDescriptor {
            op_id: OP_PAGE,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: Some(MAX_ROWS_EXAMINED),
        },
        OpDescriptor {
            op_id: OP_RESOLVE,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: Some(MAX_ROWS_EXAMINED),
        },
        OpDescriptor {
            op_id: OP_AGGREGATE,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: Some(MAX_ROWS_EXAMINED),
        },
        OpDescriptor {
            op_id: OP_DEPENDENTS,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: Some(MAX_ROWS_EXAMINED),
        },
        OpDescriptor {
            op_id: OP_LIST,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: Some(MAX_ROWS_EXAMINED),
        },
        OpDescriptor {
            op_id: OP_CREATE,
            effect: OpEffect::Mutate,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: OP_UPDATE,
            effect: OpEffect::Mutate,
            best_effort: true,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: OP_DELETE,
            effect: OpEffect::Mutate,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: Some(MAX_ROWS_EXAMINED),
        },
    ]
}

/// Finds an op of the catalog by id.
pub fn find_op(op_id: &str) -> Option<&'static OpDescriptor> {
    builtin_ops().iter().find(|op| op.op_id == op_id)
}

/// The JSON text of the catalog: `{"ops":[...]}`.
pub fn catalog_json() -> String {
    let ops: Vec<serde_json::Value> = builtin_ops().iter().map(OpDescriptor::summary).collect();
    serde_json::to_string(&serde_json::json!({ "ops": ops })).unwrap_or_else(|_| "{}".to_owned())
}

/// Serves the operations that need no host state (today: the catalog read)
/// the way a host registry serves them: the op is looked up, the request is
/// checked against the op's caps and rules, and the op runs. `Err` says the
/// request was not run (an op this host does not serve, or an id the frame
/// cannot carry); an `Ok` response holds the verdict on every item.
///
/// The registry rules live in [`check_registry_rules`], so a host that
/// serves a listed op itself (the kind-catalog read `entity.describe@1`)
/// applies the same rules before it runs the op.
pub fn invoke_builtin(request: &OpRequest) -> Result<OpResponse, String> {
    if let Some(refusal) = check_registry_rules(request)? {
        return Ok(refusal);
    }
    match find_op(&request.op_id) {
        Some(descriptor) if descriptor.op_id == OP_CATALOG => Ok(catalog_response(request)),
        _ => Err("this operation is not implemented by this host".to_owned()),
    }
}

/// The registry rules of a request, checked the way [`invoke_builtin`]
/// checks them: the op must be listed, the request must fit the op's caps, a
/// read takes no undo settings and an all-or-nothing op takes no best-effort
/// request. `Err` refuses the request as a whole (an op this host does not
/// list, or an id the frame cannot carry); `Ok(Some(_))` is the per-item
/// refusal the host sends on; `Ok(None)` lets the op run. A host that serves
/// a listed op itself calls this first, so its answer follows the same rules
/// the catalog read follows.
pub fn check_registry_rules(request: &OpRequest) -> Result<Option<OpResponse>, String> {
    let Some(descriptor) = find_op(&request.op_id) else {
        return Err(format!(
            "this host does not serve the operation {}",
            clip_text(&request.op_id)
        ));
    };
    match descriptor.check_request(request) {
        Ok(()) => {}
        Err(OpFrameError::InvalidOpId) => return Err("op id is empty or too long".to_owned()),
        Err(error) => return Ok(Some(request.error_response("InvalidRequest", &error.to_string()))),
    }
    if request.undo.is_some() && !descriptor.effect.accepts_undo() {
        return Ok(Some(request.error_response(
            "UndoNotAllowed",
            "this op opens no undo step, so it takes no undo settings",
        )));
    }
    if request.apply != OpApply::AllOrNothing && !descriptor.best_effort {
        return Ok(Some(request.error_response(
            "BestEffortNotAllowed",
            "this op applies all of its items or none",
        )));
    }
    Ok(None)
}

/// Answers a well-formed `ops.catalog@1` request: one applied item per
/// request item, each carrying the catalog.
pub fn catalog_response(request: &OpRequest) -> OpResponse {
    let catalog = catalog_json();
    OpResponse {
        request_id: request.request_id,
        results: request
            .items
            .iter()
            .map(|item| OpItemResult {
                item_id: item.item_id,
                outcome: OpItemOutcome::Applied {
                    summary_json: catalog.clone(),
                },
            })
            .collect(),
        undo_step: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JSON text of exactly `len` bytes (`len` at least 10): the wrapper
    /// `{"pad":"..."}` is 10 characters.
    fn args(len: usize) -> String {
        assert!(len >= 10);
        format!("{{\"pad\":\"{}\"}}", "x".repeat(len - 10))
    }

    fn request_of(items: Vec<OpItem>) -> OpRequest {
        OpRequest {
            request_id: 1,
            op_id: OP_CATALOG.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items,
        }
    }

    fn item(item_id: u32) -> OpItem {
        OpItem {
            item_id,
            args_json: "{}".to_owned(),
        }
    }

    fn item_with(item_id: u32, len: usize) -> OpItem {
        OpItem {
            item_id,
            args_json: args(len),
        }
    }

    #[test]
    fn op_request_roundtrip() {
        let request = OpRequest::new(7, "ops.catalog@1", 3, "{}".to_owned());
        let bytes = encode_op_request(&request).unwrap();
        assert_eq!(request, decode_op_request(&bytes).unwrap());
    }

    #[test]
    fn op_response_roundtrip() {
        let response = catalog_response(&OpRequest::new(2, OP_CATALOG, 1, "{}".to_owned()));
        let bytes = encode_op_response(&response).unwrap();
        assert_eq!(response, decode_op_response(&bytes).unwrap());
    }

    #[test]
    fn op_frame_refuses_item_count_outside_one_to_cap() {
        let many: Vec<OpItem> = (0..=MAX_OP_ITEMS as u32)
            .map(|item_id| OpItem {
                item_id,
                args_json: "{}".to_owned(),
            })
            .collect();
        assert!(matches!(
            request_of(many).check_shape(),
            Err(OpFrameError::ItemCount(257))
        ));
        assert!(matches!(
            request_of(Vec::new()).check_shape(),
            Err(OpFrameError::ItemCount(0))
        ));
    }

    #[test]
    fn op_frame_refuses_invalid_op_id_on_both_sides() {
        assert!(matches!(
            OpRequest::new(1, "", 0, "{}".to_owned()).check_shape(),
            Err(OpFrameError::InvalidOpId)
        ));
        let long = "a".repeat(MAX_OP_ID_LEN + 1);
        assert!(matches!(
            OpRequest::new(1, long, 0, "{}".to_owned()).check_shape(),
            Err(OpFrameError::InvalidOpId)
        ));
    }

    #[test]
    fn op_frame_refuses_large_item_json() {
        let at_cap = request_of(vec![OpItem {
            item_id: 0,
            args_json: args(MAX_OP_JSON_BYTES),
        }]);
        assert_eq!(at_cap.check_shape(), Ok(()));
        match request_of(vec![OpItem {
            item_id: 4,
            args_json: args(MAX_OP_JSON_BYTES + 1),
        }])
        .check_shape()
        {
            Err(OpFrameError::JsonTooLarge { item_id: 4, bytes }) => {
                assert_eq!(bytes, MAX_OP_JSON_BYTES + 1)
            }
            other => panic!("expected JsonTooLarge, got {other:?}"),
        }
    }

    #[test]
    fn op_frame_refuses_long_undo_label() {
        let mut request = OpRequest::new(1, "x.y@1", 0, "{}".to_owned());
        request.undo = Some(OpUndo {
            label: "l".repeat(MAX_OP_TEXT_LEN + 1),
            mode: OpUndoMode::Auto,
        });
        assert!(matches!(
            request.check_shape(),
            Err(OpFrameError::TextTooLong("undo label"))
        ));
    }

    #[test]
    fn op_frame_refuses_duplicate_item_ids() {
        let item = |item_id| OpItem {
            item_id,
            args_json: "{}".to_owned(),
        };
        assert!(matches!(
            request_of(vec![item(4), item(9), item(4)]).check_shape(),
            Err(OpFrameError::DuplicateItemId(4))
        ));
    }

    /// P3, encoder side: item texts that each pass their cap can still exceed
    /// the frame cap together; the encoder then refuses the frame.
    #[test]
    fn op_encoder_refuses_a_request_above_the_frame_cap() {
        let items: Vec<OpItem> = (0..5u32)
            .map(|item_id| OpItem {
                item_id,
                args_json: args(MAX_OP_JSON_BYTES),
            })
            .collect();
        let request = request_of(items);
        assert_eq!(request.check_shape(), Ok(()));
        match encode_op_request(&request) {
            Err(OpFrameError::RequestTooLarge(bytes)) => {
                assert!(bytes > MAX_OP_REQUEST_BYTES);
            }
            other => panic!("expected RequestTooLarge, got {other:?}"),
        }
    }

    /// P3, decoder side: more bytes than the cap are refused without reading
    /// the frame; garbage inside the cap is an error, never a panic.
    #[test]
    fn op_decoder_refuses_oversized_and_malformed_frames() {
        let big = vec![0u8; MAX_OP_REQUEST_BYTES + 1];
        match decode_op_request(&big) {
            Err(OpFrameError::RequestTooLarge(bytes)) => {
                assert_eq!(bytes, MAX_OP_REQUEST_BYTES + 1);
            }
            other => panic!("expected RequestTooLarge, got {other:?}"),
        }
        let big = vec![0u8; MAX_OP_RESPONSE_BYTES + 1];
        assert!(matches!(
            decode_op_response(&big),
            Err(OpFrameError::ResponseTooLarge(_))
        ));
        assert!(matches!(
            decode_op_request(&[0, 1, 2, 3]),
            Err(OpFrameError::Decode(_))
        ));
        assert!(matches!(
            decode_op_response(&[255; 16]),
            Err(OpFrameError::Decode(_))
        ));
    }

    /// P3, decoder side: a length prefix claiming a string far beyond the
    /// input is an error; the decoder never allocates it.
    #[test]
    fn op_decoder_rejects_an_oversized_string_length_prefix() {
        let mut frame = Vec::new();
        frame.extend_from_slice(&7u64.to_le_bytes()); // request_id
        frame.extend_from_slice(&u64::MAX.to_le_bytes()); // op_id claims 2^64 bytes
        assert!(matches!(
            decode_op_request(&frame),
            Err(OpFrameError::Decode(_))
        ));
    }

    /// P3, decoder side: a syntactically valid frame that breaks the shape
    /// rules after decoding is refused too.
    #[test]
    fn op_decoder_rechecks_the_shape_after_decoding() {
        let raw = request_of(vec![OpItem {
            item_id: 0,
            args_json: args(MAX_OP_JSON_BYTES + 1),
        }]);
        let bytes = bincode::serialize(&raw).unwrap();
        assert!(matches!(
            decode_op_request(&bytes),
            Err(OpFrameError::JsonTooLarge { .. })
        ));
    }

    #[test]
    fn op_response_holds_its_caps() {
        let response = |outcome| OpResponse {
            request_id: 1,
            results: vec![OpItemResult {
                item_id: 0,
                outcome,
            }],
            undo_step: None,
        };
        assert!(matches!(
            response(OpItemOutcome::Applied {
                summary_json: args(MAX_OP_JSON_BYTES + 1),
            })
            .check_shape(),
            Err(OpFrameError::JsonTooLarge { item_id: 0, .. })
        ));
        let long_text = "m".repeat(MAX_OP_TEXT_LEN + 1);
        assert!(matches!(
            response(OpItemOutcome::Rejected {
                code: "X".to_owned(),
                message: long_text,
                field_errors: Vec::new(),
            })
            .check_shape(),
            Err(OpFrameError::TextTooLong("rejection message"))
        ));
        let field_error = |path: String| OpItemOutcome::Rejected {
            code: "HostAssignedField".to_owned(),
            message: "the host assigns this field".to_owned(),
            field_errors: vec![OpFieldError {
                path,
                code: "HostAssigned".to_owned(),
                message: "not writable".to_owned(),
            }],
        };
        assert_eq!(
            response(field_error("/name".to_owned())).check_shape(),
            Ok(())
        );
        assert!(matches!(
            response(field_error("p".repeat(MAX_OP_TEXT_LEN + 1))).check_shape(),
            Err(OpFrameError::TextTooLong("field error"))
        ));
    }

    #[test]
    fn op_catalog_response_applies_every_item() {
        let request = request_of(vec![OpItem {
            item_id: 9,
            args_json: "{}".to_owned(),
        }]);
        let response = catalog_response(&request);
        assert_eq!(response.request_id, request.request_id);
        assert_eq!(response.results.len(), 1);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("expected Applied");
        };
        assert!(summary_json.starts_with("{\"ops\":["));
        assert!(summary_json.contains("\"op_id\":\"ops.catalog@1\""));
        assert!(summary_json.contains("\"effect\":\"Read\""));
        assert_eq!(response.undo_step, None);
        assert_eq!(response.check_shape(), Ok(()));
    }

    #[test]
    fn op_catalog_names_every_builtin_op_once() {
        let ids: Vec<&str> = builtin_ops().iter().map(|op| op.op_id).collect();
        // The pinned catalog order; the S03c reads joined it before the
        // S03d kind listing, and the S05a create op and the S05b update and
        // delete ops follow them.
        assert_eq!(
            ids,
            vec![
                OP_CATALOG,
                OP_DESCRIBE,
                OP_GET,
                OP_PAGE,
                OP_RESOLVE,
                OP_AGGREGATE,
                OP_DEPENDENTS,
                OP_LIST,
                OP_CREATE,
                OP_UPDATE,
                OP_DELETE
            ]
        );
    }

    /// The update and delete ops are the registry's mutating entries over
    /// existing objects: undo settings are theirs to judge (they accept
    /// them, the reads refuse them), best effort is allowed for the update
    /// op only — the plan lists deleting as atomic — and the delete op
    /// declares the shared scan cap for the group scan it runs before a
    /// removal. The nested-write cap of the update op stays at the
    /// boundary's 256.
    #[test]
    fn update_and_delete_are_listed_as_mutating_entries() {
        for op_id in [OP_UPDATE, OP_DELETE] {
            let op = find_op(op_id).unwrap_or_else(|| panic!("{op_id} is registered"));
            assert_eq!(op.effect, OpEffect::Mutate, "{op_id}");
            assert!(op.effect.accepts_undo(), "{op_id}");
            assert_eq!(
                op.best_effort,
                op_id == OP_UPDATE,
                "{op_id} takes best-effort requests only when it declares them"
            );
            assert_eq!(op.max_items, MAX_OP_ITEMS as u32, "{op_id}");
            assert_eq!(op.max_item_json_bytes, MAX_OP_JSON_BYTES as u32, "{op_id}");
            assert_eq!(op.max_request_bytes, MAX_OP_REQUEST_BYTES as u32, "{op_id}");
            assert_eq!(op.max_response_bytes, MAX_OP_RESPONSE_BYTES as u32, "{op_id}");
            let expected_rows = if op_id == OP_DELETE {
                Some(MAX_ROWS_EXAMINED)
            } else {
                None
            };
            assert_eq!(op.max_rows_examined, expected_rows, "{op_id}");
            let mut request = OpRequest::new(13, op_id, 1, "{}".to_owned());
            request.undo = Some(OpUndo {
                label: "Plugin write".to_owned(),
                mode: OpUndoMode::Auto,
            });
            assert_eq!(check_registry_rules(&request), Ok(None), "{op_id}");
            // Best effort passes the registry rules for the update op and
            // is refused per item for the delete op.
            request.apply = OpApply::BestEffort;
            if op_id == OP_UPDATE {
                assert_eq!(
                    check_registry_rules(&request),
                    Ok(None),
                    "{op_id} accepts a best-effort request at the registry"
                );
            } else {
                let refusal = check_registry_rules(&request)
                    .unwrap()
                    .expect("a per-item refusal");
                assert!(matches!(
                    &refusal.results[0].outcome,
                    OpItemOutcome::Rejected { code, .. } if code == "BestEffortNotAllowed"
                ));
            }
        }
        assert_eq!(MAX_UPDATE_WRITES, 256);
    }

    #[test]
    fn describe_op_is_listed_with_its_caps() {
        let listed = catalog_json();
        assert!(listed.contains("\"op_id\":\"entity.describe@1\""));
        let op = find_op(OP_DESCRIBE).expect("describe is registered");
        assert_eq!(op.effect, OpEffect::Read);
        assert!(!op.best_effort);
        assert_eq!(op.max_items, MAX_OP_ITEMS as u32);
        assert_eq!(op.max_item_json_bytes, MAX_OP_JSON_BYTES as u32);
        // The catalog is host metadata, not document rows: no scan cap.
        assert_eq!(op.max_rows_examined, None);
    }

    /// The bounded reads are registry entries of the same frame: each is a
    /// read (no undo, no best effort) that declares the shared scan cap and
    /// rides the frame caps unchanged.
    #[test]
    fn read_ops_are_listed_with_their_caps() {
        for op_id in [OP_GET, OP_PAGE, OP_RESOLVE] {
            let listed = catalog_json();
            assert!(listed.contains(&format!("\"op_id\":\"{op_id}\"")));
            let op = find_op(op_id).unwrap_or_else(|| panic!("{op_id} is registered"));
            assert_eq!(op.effect, OpEffect::Read, "{op_id}");
            assert!(!op.best_effort, "{op_id}");
            assert_eq!(op.max_items, MAX_OP_ITEMS as u32, "{op_id}");
            assert_eq!(op.max_item_json_bytes, MAX_OP_JSON_BYTES as u32, "{op_id}");
            assert_eq!(op.max_request_bytes, MAX_OP_REQUEST_BYTES as u32, "{op_id}");
            assert_eq!(op.max_response_bytes, MAX_OP_RESPONSE_BYTES as u32, "{op_id}");
            assert_eq!(
                op.max_rows_examined,
                Some(MAX_ROWS_EXAMINED),
                "{op_id} declares the shared scan cap"
            );
        }
    }

    /// The scan cap is the boundary's at-most value: a read op never
    /// declares more than 100,000 rows examined.
    #[test]
    fn scan_cap_stays_at_the_boundary_value() {
        assert_eq!(MAX_ROWS_EXAMINED, 100_000);
        for op in builtin_ops() {
            assert!(op
                .max_rows_examined
                .is_none_or(|rows| rows <= MAX_ROWS_EXAMINED));
        }
    }

    /// A read refuses undo settings and best effort per item, whichever
    /// document-data read it names.
    #[test]
    fn read_ops_refuse_undo_and_best_effort_like_the_catalog() {
        for op_id in [OP_GET, OP_PAGE, OP_RESOLVE] {
            let mut request = OpRequest::new(8, op_id, 1, "{}".to_owned());
            request.undo = Some(OpUndo {
                label: "read".to_owned(),
                mode: OpUndoMode::Auto,
            });
            let refusal = check_registry_rules(&request)
                .unwrap()
                .expect("a per-item refusal");
            assert!(matches!(
                &refusal.results[0].outcome,
                OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"
            ));
            let mut request = OpRequest::new(9, op_id, 1, "{}".to_owned());
            request.apply = OpApply::BestEffort;
            let refusal = check_registry_rules(&request)
                .unwrap()
                .expect("a per-item refusal");
            assert!(matches!(
                &refusal.results[0].outcome,
                OpItemOutcome::Rejected { code, .. } if code == "BestEffortNotAllowed"
            ));
        }
    }

    /// The aggregate and dependents reads are registry entries of the same
    /// frame: each is a read (no undo, no best effort) that declares the
    /// shared scan cap and rides the frame caps unchanged, and the summary
    /// list the dependents read reports holds at most
    /// [`MAX_SUMMARY_ENTRIES`] entries.
    #[test]
    fn aggregate_and_dependents_are_listed_with_their_caps() {
        for op_id in [OP_AGGREGATE, OP_DEPENDENTS] {
            let listed = catalog_json();
            assert!(listed.contains(&format!("\"op_id\":\"{op_id}\"")));
            let op = find_op(op_id).unwrap_or_else(|| panic!("{op_id} is registered"));
            assert_eq!(op.effect, OpEffect::Read, "{op_id}");
            assert!(!op.best_effort, "{op_id}");
            assert_eq!(op.max_items, MAX_OP_ITEMS as u32, "{op_id}");
            assert_eq!(op.max_item_json_bytes, MAX_OP_JSON_BYTES as u32, "{op_id}");
            assert_eq!(op.max_request_bytes, MAX_OP_REQUEST_BYTES as u32, "{op_id}");
            assert_eq!(op.max_response_bytes, MAX_OP_RESPONSE_BYTES as u32, "{op_id}");
            assert_eq!(
                op.max_rows_examined,
                Some(MAX_ROWS_EXAMINED),
                "{op_id} declares the shared scan cap"
            );
            let mut request = OpRequest::new(10, op_id, 1, "{}".to_owned());
            request.undo = Some(OpUndo {
                label: "read".to_owned(),
                mode: OpUndoMode::Auto,
            });
            let refusal = check_registry_rules(&request)
                .unwrap()
                .expect("a per-item refusal");
            assert!(matches!(
                &refusal.results[0].outcome,
                OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"
            ));
        }
        assert_eq!(MAX_SUMMARY_ENTRIES, 64);
    }

    /// The create op is the registry's first mutating entry: undo settings
    /// are its to judge (it accepts them, the reads refuse them), best
    /// effort is refused for it (create is all-or-nothing per request), and
    /// it reads no document rows. The stateless builtin invoker lists it
    /// but does not serve it — the host serves it from its kind registry,
    /// the way it serves the reads.
    #[test]
    fn create_op_is_listed_as_the_first_mutating_entry() {
        let listed = catalog_json();
        assert!(listed.contains("\"op_id\":\"entity.create@1\""));
        let op = find_op(OP_CREATE).expect("create is registered");
        assert_eq!(op.effect, OpEffect::Mutate);
        assert!(op.effect.accepts_undo());
        assert!(!op.best_effort);
        assert_eq!(op.max_items, MAX_OP_ITEMS as u32);
        assert_eq!(op.max_item_json_bytes, MAX_OP_JSON_BYTES as u32);
        assert_eq!(op.max_request_bytes, MAX_OP_REQUEST_BYTES as u32);
        assert_eq!(op.max_response_bytes, MAX_OP_RESPONSE_BYTES as u32);
        // One item creates one object through the host's creation functions:
        // no rows are examined.
        assert_eq!(op.max_rows_examined, None);
        // Undo settings pass the registry rules; a best-effort request is
        // refused per item, like on a read.
        let mut request = OpRequest::new(12, OP_CREATE, 1, "{}".to_owned());
        request.undo = Some(OpUndo {
            label: "Add points".to_owned(),
            mode: OpUndoMode::Auto,
        });
        assert_eq!(check_registry_rules(&request), Ok(None));
        request.apply = OpApply::BestEffort;
        let refusal = check_registry_rules(&request)
            .unwrap()
            .expect("a per-item refusal");
        assert!(matches!(
            &refusal.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "BestEffortNotAllowed"
        ));
        // The stateless builtin invoker answers only the catalog read; the
        // host serves create itself.
        request.apply = OpApply::AllOrNothing;
        assert!(check_registry_rules(&request).unwrap().is_none());
        assert!(invoke_builtin(&request)
            .unwrap_err()
            .contains("not implemented"));
    }

    /// The stateless builtin invoker answers only the catalog read; the kind
    /// catalog is served by the host's registry, which applies the same
    /// registry rules through `check_registry_rules`.
    #[test]
    fn invoke_builtin_answers_only_the_catalog_read() {
        let describe = OpRequest::new(5, OP_DESCRIBE, 1, r#"{"kind":"alignment"}"#.to_owned());
        assert_eq!(check_registry_rules(&describe).unwrap().is_none(), true);
        let refusal = invoke_builtin(&describe).unwrap_err();
        assert!(refusal.contains("not implemented"), "{refusal}");
    }

    #[test]
    fn check_registry_rules_refuse_undo_and_unknown_ops_like_the_invoker() {
        let mut request = OpRequest::new(6, OP_DESCRIBE, 1, "{}".to_owned());
        request.undo = Some(OpUndo {
            label: "describe".to_owned(),
            mode: OpUndoMode::Auto,
        });
        let refusal = check_registry_rules(&request)
            .unwrap()
            .expect("a per-item refusal");
        assert!(matches!(
            &refusal.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"
        ));
        let unknown = OpRequest::new(7, "civil.update@1", 1, "{}".to_owned());
        assert!(check_registry_rules(&unknown)
            .unwrap_err()
            .contains("does not serve"));
    }

    #[test]
    fn op_error_response_rejects_every_item_with_undo_and_applies_nothing() {
        let request = request_of(vec![OpItem {
            item_id: 1,
            args_json: "{}".to_owned(),
        }]);
        let response = request.error_response("InvalidRequest", "not a frame");
        assert_eq!(response.results.len(), 1);
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "InvalidRequest"
        ));
        assert_eq!(response.undo_step, None);
    }

    /// The catalog read does not judge undo settings: a plugin that sends them
    /// for it is refused by the registry rule, not silently applied.
    #[test]
    fn op_effect_undo_rule() {
        assert!(!OpEffect::Read.accepts_undo());
        assert!(OpEffect::Mutate.accepts_undo());
        assert!(!OpEffect::Stage.accepts_undo());
        assert!(!OpEffect::Control.accepts_undo());
    }

    #[test]
    fn op_catalog_lists_the_caps_of_its_op() {
        let listed = catalog_json();
        assert!(listed.contains("\"op_id\":\"ops.catalog@1\""));
        assert!(listed.contains("\"effect\":\"Read\""));
        assert!(listed.contains("\"max_items\":256"));
        assert!(listed.contains("\"max_request_bytes\":262144"));
        assert!(listed.contains("\"max_rows_examined\":null"));
        assert!(serde_json::from_str::<serde_json::Value>(&listed).is_ok());
    }

    #[test]
    fn op_descriptor_checks_its_own_caps() {
        let op = OpDescriptor {
            op_id: "test.read@1",
            effect: OpEffect::Read,
            best_effort: false,
            max_items: 2,
            max_item_json_bytes: 256,
            max_request_bytes: 128,
            max_response_bytes: 1024,
            max_rows_examined: None,
        };
        assert_eq!(
            op.check_request(&request_of(vec![
                OpItem {
                    item_id: 0,
                    args_json: "{}".to_owned(),
                },
                OpItem {
                    item_id: 1,
                    args_json: "{}".to_owned(),
                },
            ])),
            Ok(())
        );
        assert!(matches!(
            op.check_request(&request_of(vec![item(0), item(1), item(2),])),
            Err(OpFrameError::ItemCount(3))
        ));
        assert!(matches!(
            op.check_request(&request_of(vec![item_with(0, 257)])),
            Err(OpFrameError::JsonTooLarge {
                item_id: 0,
                bytes: 257
            })
        ));
        let wide = request_of(vec![item_with(0, 200), item_with(1, 200)]);
        match op.check_request(&wide) {
            Err(OpFrameError::RequestTooLarge(bytes)) => assert!(bytes > 128),
            other => panic!("expected RequestTooLarge, got {other:?}"),
        }
    }

    /// P3: random byte strings up to well above the cap are refused or
    /// decoded without a panic, whichever the bytes allow.
    #[test]
    fn op_decoder_survives_random_bytes() {
        let mut state: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for len in [
            0usize,
            1,
            7,
            8,
            9,
            64,
            1024,
            MAX_OP_REQUEST_BYTES - 1,
            MAX_OP_REQUEST_BYTES,
            MAX_OP_REQUEST_BYTES + 1,
            MAX_OP_REQUEST_BYTES + 4096,
            MAX_OP_RESPONSE_BYTES + 1,
        ] {
            let bytes: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            let _ = decode_op_request(&bytes);
            let _ = decode_op_response(&bytes);
        }
    }

    #[test]
    fn op_request_size_holds_the_frame_cap() {
        let items: Vec<OpItem> = (0..5u32)
            .map(|item_id| OpItem {
                item_id,
                args_json: args(MAX_OP_JSON_BYTES),
            })
            .collect();
        assert!(matches!(
            request_size(&request_of(items)),
            Err(OpFrameError::RequestTooLarge(_))
        ));
        assert!(request_size(&request_of(vec![item(0)])).is_ok());
    }

    #[test]
    fn op_response_caps_its_field_errors() {
        let field_errors: Vec<OpFieldError> = (0..=MAX_OP_FIELD_ERRORS as u32)
            .map(|n| OpFieldError {
                path: format!("/f{n}"),
                code: "X".to_owned(),
                message: "why".to_owned(),
            })
            .collect();
        let response = OpResponse {
            request_id: 1,
            results: vec![OpItemResult {
                item_id: 0,
                outcome: OpItemOutcome::Rejected {
                    code: "X".to_owned(),
                    message: "why".to_owned(),
                    field_errors,
                },
            }],
            undo_step: None,
        };
        match response.check_shape() {
            Err(OpFrameError::TooManyFieldErrors(count)) => {
                assert_eq!(count, MAX_OP_FIELD_ERRORS + 1)
            }
            other => panic!("expected TooManyFieldErrors, got {other:?}"),
        }
    }

    /// B1 (shape): the op frames consist of text and small integers only.
    /// Every type their wire shape contains is an op frame type, a string, a
    /// small integer, or a container of those; no document, entity, geometry
    /// or record type can appear in a frame.
    #[test]
    fn op_frames_carry_no_document_or_geometry_type() {
        use serde_reflection::{
            ContainerFormat, Format, Named, Samples, Tracer, TracerConfig, VariantFormat,
        };

        let samples_of = || {
            let mut samples = Samples::new();
            let mut request = OpRequest::new(1, OP_CATALOG, 0, "{}".to_owned());
            request.undo = Some(OpUndo {
                label: "Edit".to_owned(),
                mode: OpUndoMode::Auto,
            });
            let _ = Tracer::new(TracerConfig::default()).trace_value(&mut samples, &request);
            let mut tracer = Tracer::new(TracerConfig::default());
            tracer
                .trace_value(&mut samples, &OpUndoMode::JoinExisting)
                .unwrap();
            tracer
                .trace_value(&mut samples, &OpApply::BestEffort)
                .unwrap();
            let applied = OpItemOutcome::Applied {
                summary_json: "{}".to_owned(),
            };
            let rejected = OpItemOutcome::Rejected {
                code: "Code".to_owned(),
                message: "why".to_owned(),
                field_errors: vec![OpFieldError {
                    path: "/name".to_owned(),
                    code: "Code".to_owned(),
                    message: "why".to_owned(),
                }],
            };
            tracer.trace_value(&mut samples, &applied).unwrap();
            tracer.trace_value(&mut samples, &rejected).unwrap();
            for effect in [
                OpEffect::Read,
                OpEffect::Mutate,
                OpEffect::Stage,
                OpEffect::Control,
            ] {
                tracer.trace_value(&mut samples, &effect).unwrap();
            }
            let response = OpResponse {
                request_id: 1,
                results: vec![
                    OpItemResult {
                        item_id: 0,
                        outcome: applied,
                    },
                    OpItemResult {
                        item_id: 1,
                        outcome: rejected,
                    },
                ],
                undo_step: Some(OpUndoStep {
                    step_id: 4,
                    label: "Edit".to_owned(),
                }),
            };
            tracer.trace_value(&mut samples, &response).unwrap();
            tracer.trace_value(&mut samples, &request).unwrap();
            tracer.registry().unwrap()
        };
        let registry = samples_of();

        const FRAME_TYPES: [&str; 11] = [
            "OpRequest",
            "OpResponse",
            "OpUndo",
            "OpUndoMode",
            "OpUndoStep",
            "OpItem",
            "OpItemResult",
            "OpItemOutcome",
            "OpApply",
            "OpFieldError",
            "OpEffect",
        ];

        /// Text, small integers, the frame types, and an option or a list of
        /// those are the whole vocabulary of a frame.
        fn allowed(format: &Format, depth: usize) -> bool {
            if depth > 8 {
                return false;
            }
            match format {
                Format::Str | Format::U32 | Format::U64 | Format::Bool => true,
                Format::TypeName(name) => FRAME_TYPES.contains(&name.as_str()),
                Format::Option(inner) | Format::Seq(inner) => allowed(inner, depth + 1),
                Format::Tuple(parts) => parts.iter().all(|part| allowed(part, depth + 1)),
                _ => false,
            }
        }

        fn fields_allowed(fields: &[Named<Format>]) -> bool {
            fields.iter().all(|field| allowed(&field.value, 0))
        }

        fn container_allowed(container: &ContainerFormat) -> bool {
            match container {
                ContainerFormat::UnitStruct => true,
                ContainerFormat::Struct(fields) => fields_allowed(fields),
                ContainerFormat::NewTypeStruct(format) => allowed(format, 0),
                ContainerFormat::TupleStruct(formats) => {
                    formats.iter().all(|format| allowed(format, 0))
                }
                ContainerFormat::Enum(variants) => {
                    variants.iter().all(|(_, variant)| match &variant.value {
                        VariantFormat::Unit => true,
                        VariantFormat::NewType(format) => allowed(format, 0),
                        VariantFormat::Tuple(formats) => {
                            formats.iter().all(|format| allowed(format, 0))
                        }
                        VariantFormat::Struct(fields) => fields_allowed(fields),
                        VariantFormat::Variable(_) => false,
                    })
                }
            }
        }

        assert!(registry.len() >= FRAME_TYPES.len());
        for (name, container) in registry.iter() {
            assert!(
                FRAME_TYPES.contains(&name.as_str()),
                "{name} is not an op frame type (traced: {:?})",
                registry.keys().collect::<Vec<_>>()
            );
            assert!(
                container_allowed(container),
                "{name} carries a type outside the frame vocabulary"
            );
        }
        for frame_type in FRAME_TYPES {
            assert!(registry.contains_key(frame_type), "{frame_type} was traced");
        }
    }
}
