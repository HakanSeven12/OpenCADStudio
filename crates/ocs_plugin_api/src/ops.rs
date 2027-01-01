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
//! state; the plugin's own command read `ops.commands@1` (stage S07), which
//! the host answers from the calling plugin's parsed declarations; the
//! kind-catalog read
//! `entity.describe@1`, which the host answers from its kind registry
//! (stage S03a); the bounded value reads `entity.get@1`, `entity.page@1`
//! and `entity.resolve@1` (stage S03b), which the host answers from resident
//! document data under each op's caps; the kind listing `entity.list@1`
//! (stage S03d), which answers the objects of one kind in bounded pages;
//! the aggregate and dependents reads `entity.aggregate@1` and
//! `entity.dependents@1` (stage S03c); the read-grant control
//! `entity.read_grant@1` (stage S03d), which the host answers from its
//! per-plugin grant ledger and which the object-data reads consume;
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

/// Most items one request of `drawing.write@1` may carry. A long object
/// arrives in many items, and every request that adds to it costs the host the
/// whole object again: a mesh of a million vertices in requests of
/// [`MAX_OP_REQUEST_BYTES`] was not done after twenty minutes.
pub const MAX_WRITE_ITEMS: usize = 4096;

/// Most bytes of one encoded request of `drawing.write@1`.
pub const MAX_WRITE_REQUEST_BYTES: usize = 64 * 1024 * 1024;

/// Most items and most encoded bytes of a request of `op_id`.
fn request_caps(op_id: &str) -> (usize, usize) {
    if op_id == crate::drawing::OP_DRAWING_WRITE {
        (MAX_WRITE_ITEMS, MAX_WRITE_REQUEST_BYTES)
    } else {
        (MAX_OP_ITEMS, MAX_OP_REQUEST_BYTES)
    }
}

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

/// The read op that pages the boundary of one solid or surface (API v82):
/// its faces with their surfaces, and its edges with the faces they join.
/// Each item names a handle, a `collection` (`"faces"` or `"edges"`),
/// optionally a `range` (`{"first":0,"limit":200}`, at most
/// [`SOLID_BOUNDARY_MAX_LIMIT`] rows), the expected drawing revision, and the
/// caller's read grant.
///
/// The answer is `{rev, faces, edges, rows, next}`: the number of faces and
/// of edges, the rows of the page, and the first row of the next page
/// (`null` after the last). A page ends early when the next row would not
/// fit one answer, so a caller follows `next`. A row's `index` holds while
/// the solid is unchanged: a next page names the first page's `rev` as
/// `expected_rev`. Lengths are in drawing units, angles in radians; every
/// direction is a unit vector.
///
/// A face row is `{index, surface, loops}`; `loops` counts the edges of each
/// loop round the face. Its surface, by `kind`:
///
/// - `plane`: `origin`, `normal` (out of the material);
/// - `cylinder`: `origin`, `axis`, `radius`, `convex`;
/// - `cone`: `origin`, `axis`, `radius`, `half_angle`, `convex`; at distance
///   `v` along the axis its radius is `radius + v * tan(half_angle)`;
/// - `sphere`: `center`, `radius`, `convex`;
/// - `torus`: `center`, `axis`, `major_radius`, `minor_radius`, `convex`;
/// - `other`: a surface given by none of these.
///
/// `convex` says that the material lies on the inner side, as on a shaft and
/// the outside of a bend, not as in a hole and the inside of a bend.
///
/// An edge row is `{index, curve, start, end, uses}`. A use is `{face, loop,
/// position, forward}`: where the edge sits in that face's loops, and whether
/// the loop runs from `start` to `end`. Two uses on two faces make the faces
/// neighbours; two on one face are its seam; one is an open border. Going
/// round a loop in `position` order, seen from outside the material, the face
/// lies on the left. Its curve, by `kind`:
///
/// - `line`;
/// - `circle`: `center`, `axis`, `radius`, `mid`;
/// - `ellipse`: `center`, `major`, `minor` (half axes as vectors), `mid`;
/// - `other`: `points` along the edge.
///
/// `mid` is the middle point of the edge, which tells an arc from the rest
/// of its circle.
pub const OP_SOLID_BOUNDARY: &str = "solid.boundary@1";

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

/// The read op that answers the calling plugin's own declared commands
/// (stage S07). Each item is answered with `{"plugin":..., "commands":[...]}`
/// — the `commands` key of the plugin's declarations, parsed and validated
/// once when the plugin loaded ([`parse_declared_commands`]). The op needs
/// the calling plugin's id, which only the host's registry dispatch carries,
/// so the stateless builtin invoker lists it without answering it. The
/// stage S07 placement keys (`applies_to`, `ribbon`, `quad`) are read since
/// S07's binding stage; the host places the bound commands and enables them
/// only where they apply. The kind `Recipe` waits for a later stage.
pub const OP_COMMANDS: &str = "ops.commands@1";

/// Most commands one plugin may declare; the excess is dropped with one
/// problem line for the plugin.
pub const MAX_COMMANDS: usize = 256;

/// The dispatch scheme a placed declared command rides (stage S07):
/// `plugincommand:<plugin id>:<command id>`. The host routes it to the
/// declared command's run — a `HostOp` kind through the host's registry
/// under the declaring plugin's identity, a `Command` kind through the
/// ordinary command dispatch the plugin carries out itself. The ribbon
/// buttons and context-menu entries the host places for declared commands
/// dispatch exactly this string, and the host's dispatcher answers it;
/// typed input that names it reaches the same checked run.
pub const PLUGIN_COMMAND_PREFIX: &str = "plugincommand:";

/// The control op that grants a plugin its read budget (stage S03d). Each
/// item carries the row, byte and window sizes it wants
/// (`requested_rows`, `requested_bytes`, `window_ms`, each an unsigned
/// number above zero) and the host answers with the grant it holds from
/// then on: `grant_id`, `row_cap`, `byte_cap` and `expires_at_ms` — each
/// at most the host's advertised maximum (the catalog read
/// [`OP_CATALOG`] carries them under `read_grant`). One grant serves one
/// authenticated plugin on one document: renewing a grant whose window is
/// still open returns it unchanged, with the consumption it already
/// carries, so reading through a window cannot be reset by asking again;
/// only a grant acquired after the window closed starts fresh. The grant
/// is never persisted and never enters the undo stack. Every item of a
/// request is answered with the same grant: the items of one request
/// describe one acquire. The object-data
/// reads (`entity.get@1`, `entity.page@1`, `entity.list@1`,
/// `entity.aggregate@1`, `entity.dependents@1`) name the `grant_id` on
/// every item and consume the rows they examine and the answer bytes they
/// spend; a read without a grant, or past what the grant has left, is
/// refused with a reason and no partial answer.
pub const OP_READ_GRANT: &str = "entity.read_grant@1";

/// Most rows one read grant may cover. A request above it is granted at
/// the maximum; the host advertises the value in the catalog.
pub const READ_GRANT_MAX_ROWS: u64 = 1_000_000;

/// Most answer bytes one read grant may cover. A request above it is
/// granted at the maximum; the host advertises the value in the catalog.
pub const READ_GRANT_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Most milliseconds one read grant's window may stay open. A request
/// above it is granted at the maximum; the host advertises the value in
/// the catalog.
pub const READ_GRANT_MAX_WINDOW_MS: u64 = 3_600_000;

/// The read grant one plugin holds for one drawing (API v65): the id every
/// read of the plugin for that drawing names, whose rows and answer bytes the
/// reads spend. It is the answer of [`OP_READ_GRANT`], kept by the plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadGrant {
    pub grant_id: String,
    pub row_cap: u64,
    pub byte_cap: u64,
    pub expires_at_ms: u64,
}

impl ReadGrant {
    /// The request that acquires a grant of the sizes asked for: rows, answer
    /// bytes and a window in milliseconds, each above zero. A request above a
    /// maximum of [`READ_GRANT_MAX_ROWS`], [`READ_GRANT_MAX_BYTES`] or
    /// [`READ_GRANT_MAX_WINDOW_MS`] is granted at the maximum.
    pub fn request(id: u64, requested_rows: u64, requested_bytes: u64, window_ms: u64) -> Result<OpRequest, String> {
        let args = serde_json::json!({
            "requested_rows": requested_rows,
            "requested_bytes": requested_bytes,
            "window_ms": window_ms,
        })
        .to_string();
        Ok(OpRequest::new(id, OP_READ_GRANT, 1, args))
    }

    /// The grant the host's answer to [`Self::request`] names, or the refusal
    /// of its first item.
    pub fn from_answer(answer: &OpResponse) -> Result<Self, OpRefusal> {
        let refusal = || OpRefusal::new("BadAnswer", "the host's answer names no grant");
        match answer.results.first().map(|result| &result.outcome) {
            Some(OpItemOutcome::Rejected { .. }) => Err(answer
                .first_refusal()
                .expect("a rejected item is a refusal")),
            Some(OpItemOutcome::Applied { summary_json }) => {
                let summary: serde_json::Value = serde_json::from_str(summary_json)
                    .map_err(|_| refusal())?;
                let grant_id = summary
                    .get("grant_id")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(refusal)?
                    .to_owned();
                let number = |name: &str| summary.get(name).and_then(serde_json::Value::as_u64).unwrap_or(0);
                Ok(Self {
                    grant_id,
                    row_cap: number("row_cap"),
                    byte_cap: number("byte_cap"),
                    expires_at_ms: number("expires_at_ms"),
                })
            }
            None => Err(refusal()),
        }
    }

    /// Whether the host refused the grant a read named: the caller holds no
    /// grant for this drawing, or the one it named is unknown or expired.
    /// The codes are the host's (see the [`OP_READ_GRANT`] guide).
    pub fn refused(answer: &OpResponse) -> bool {
        answer.results.iter().any(|result| {
            matches!(
                &result.outcome,
                OpItemOutcome::Rejected { code, .. }
                    if matches!(code.as_str(), "NoReadGrant" | "UnknownGrant" | "GrantExpired")
            )
        })
    }

    /// Name the grant on every item of a read: the object-data reads take it
    /// as `grant_id` beside the item's own arguments.
    pub fn stamp(&self, request: &mut OpRequest) {
        for item in &mut request.items {
            if let Ok(mut args) = serde_json::from_str::<serde_json::Value>(&item.args_json) {
                if let Some(args) = args.as_object_mut() {
                    args.insert("grant_id".to_owned(), serde_json::json!(self.grant_id));
                    item.args_json = serde_json::Value::Object(std::mem::take(args)).to_string();
                }
            }
        }
    }
}

/// Run a read under a grant, acquiring one when `grant` is `None` and naming
/// it on the request's items (API v65); a read whose grant the host refuses
/// is run once more under a grant acquired afresh. `invoke` runs a request
/// frame; its `Err` is the host's reason for not running a frame.
///
/// `Err` says why no answer came: the host gave no grant, or did not run a
/// frame.
pub fn read_with_grant(
    mut invoke: impl FnMut(&OpRequest) -> Result<OpResponse, String>,
    grant: &mut Option<ReadGrant>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    fn acquire(
        invoke: &mut impl FnMut(&OpRequest) -> Result<OpResponse, String>,
        id: u64,
    ) -> Result<ReadGrant, String> {
        let answer = invoke(&ReadGrant::request(
            id,
            READ_GRANT_MAX_ROWS,
            READ_GRANT_MAX_BYTES,
            READ_GRANT_MAX_WINDOW_MS,
        )?)?;
        ReadGrant::from_answer(&answer).map_err(|refusal| refusal.text())
    }
    for _ in 0..2 {
        if grant.is_none() {
            *grant = Some(acquire(&mut invoke, request.request_id)?);
        }
        let mut named = request.clone();
        grant
            .as_ref()
            .expect("a grant is held here")
            .stamp(&mut named);
        let answer = invoke(&named)?;
        if !ReadGrant::refused(&answer) {
            return Ok(answer);
        }
        *grant = None;
    }
    Err("the host refused the read grant it just gave".to_owned())
}

/// One refused item as the plugin reads it (API v65): the host's code and
/// message with the errors of the fields it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpRefusal {
    pub code: String,
    pub message: String,
    pub field_errors: Vec<OpFieldError>,
}

impl OpRefusal {
    /// A refusal of the plugin's own making, for an answer it cannot read.
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: clip_text(code),
            message: clip_text(&message.into()),
            field_errors: Vec::new(),
        }
    }

    /// The refusal names the host's reasons for its fields.
    pub fn from(code: &str, message: &str, field_errors: &[OpFieldError]) -> Self {
        Self {
            code: code.to_owned(),
            message: message.to_owned(),
            field_errors: field_errors.to_owned(),
        }
    }

    /// Code, message and up to three field errors on one line.
    pub fn text(&self) -> String {
        let mut text = format!("{}: {}", self.code, self.message);
        for error in self.field_errors.iter().take(3) {
            text.push_str(&format!(" [{}: {}]", error.path, error.message));
        }
        text
    }
}

impl OpItemOutcome {
    /// The refusal when the host rejected the item.
    pub fn refusal(&self) -> Option<OpRefusal> {
        match self {
            Self::Rejected { code, message, field_errors } => {
                Some(OpRefusal::from(code, message, field_errors))
            }
            Self::Applied { .. } => None,
        }
    }
}

impl OpResponse {
    /// The first refusal among the answer's items.
    pub fn first_refusal(&self) -> Option<OpRefusal> {
        self.results.iter().find_map(|result| result.outcome.refusal())
    }
}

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

/// Most rows one `solid.boundary@1` page serves, and the rows it serves when
/// its range names no limit.
pub const SOLID_BOUNDARY_MAX_LIMIT: u32 = 1_000;

/// Most field paths one `entity.get@1` item may carry.
pub const MAX_GET_PATHS: usize = 64;

/// Most rows one `entity.page@1` page serves.
pub const PAGE_MAX_LIMIT: u32 = 200;

/// The rows one `entity.page@1` page serves when its range names none.
pub const PAGE_DEFAULT_LIMIT: u32 = 50;

/// Stages a provisional preview overlay (`entity.stage@1`, stage S09 part
/// 3): the calling plugin hands the host a bounded preview-wire display for
/// the gesture it runs, and the host shows it until the plugin discards it
/// or the host tears it down. Never persisted, never in undo. The item
/// carries `{"key": string, "wires": [...], "kind"?: string, "ref"?,
/// "expected_rev"?: u64}`; the wire shapes are the existing preview wires.
pub const OP_STAGE: &str = "entity.stage@1";

/// Discards a staged overlay (`entity.stage_discard@1`, stage S09 part 3).
/// The item carries `{"key": string}` for one overlay or `{"all": true}`
/// for the calling plugin's whole set; discarding an unknown key is
/// refused with a reason.
pub const OP_STAGE_DISCARD: &str = "entity.stage_discard@1";

/// Shows graphics with an existing object (`entity.graphics_set@1`, API v89).
/// Each item carries `{"owner": handle, "parts": [...], "mode"?: "append" |
/// "replace",
/// "paper_anchor"?: [x, y, z], "expected_rev"?: u64}` and replaces what the
/// plugin showed with that object; an empty list takes it away. The parts are
/// `line`, `polyline`, `circle`, `arc`, `fill`, `text` and, from API v106,
/// `wipeout` (a polygon that hides what lies under the object), in world units, or
/// in paper units about `paper_anchor`, drawn at the annotation scale of each
/// view. The host draws, plots, highlights and picks them as part of the
/// object; with `"mode": "replace"` (API v100) in place of its own lines. A
/// part may name a `color` index, and a stroked one from API v107 a
/// `lineweight` ([`crate::drawing::ObjectLineweight`]). `"scales"` (API v107):
/// `[{"scale": units, "parts": [...]}]` has parts of their own for views of
/// those annotation scales; `parts` is for all others.
/// Nothing is saved, no undo step opens and the drawing stays clean.
pub const OP_GRAPHICS_SET: &str = "entity.graphics_set@1";

/// Takes away what the plugin shows (`entity.graphics_clear@1`, API v89):
/// `{"owner": handle}` for one object, `{"all": true}` for the drawing.
pub const OP_GRAPHICS_CLEAR: &str = "entity.graphics_clear@1";

/// Most parts one object may show for one plugin.
pub const MAX_GRAPHICS_PARTS: usize = 256;

/// Most annotation scales one object may show parts of their own for.
pub const MAX_GRAPHICS_SCALES: usize = 32;

/// Most parts one plugin may show in one drawing.
pub const MAX_GRAPHICS_TOTAL_PARTS: usize = 100_000;

/// Most points one polyline part carries.
pub const MAX_GRAPHICS_POINTS: usize = 2_000;

/// Most points one wipeout part carries.
pub const MAX_GRAPHICS_MASK_POINTS: usize = 1_000;

/// Most characters one text part carries.
pub const MAX_GRAPHICS_TEXT_CHARS: usize = 1_000;

/// Most provisional overlays one plugin may hold on one drawing tab. A
/// stage above the cap is refused with a reason (the boundary's overlay
/// cap).
pub const MAX_STAGE_OVERLAYS: usize = 64;

/// Most bytes one staged overlay's wire list may encode (the boundary's
/// per-overlay cap).
pub const MAX_STAGE_OVERLAY_BYTES: usize = 1024 * 1024;

/// Most wires one staged overlay carries (the display payload's per-frame
/// primitive cap).
pub const MAX_STAGE_WIRES: usize = 256;

/// Most characters one staged overlay's key may carry (the plugin-supplied
/// text cap).
pub const MAX_STAGE_KEY_CHARS: usize = 200;

/// Most milliseconds a staged overlay may go without a re-stage of the
/// same key before the host tears it down (the settle deadline the stage's
/// plan names; the plan gives no value, so the host applies this one).
pub const STAGE_MAX_AGE_MS: u64 = 600_000;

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
    /// One or more items, at most [`MAX_OP_ITEMS`] ([`MAX_WRITE_ITEMS`] for
    /// `drawing.write@1`).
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
    /// No item, or more than the op takes.
    ItemCount(usize),
    /// A text field exceeds [`MAX_OP_TEXT_LEN`]; names the field.
    TextTooLong(&'static str),
    /// An item's JSON text exceeds [`MAX_OP_JSON_BYTES`].
    JsonTooLarge { item_id: u32, bytes: usize },
    /// Duplicate `item_id` values.
    DuplicateItemId(u32),
    /// The encoded request exceeds what the op takes.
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
                write!(f, "an op request does not carry {n} items")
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
                "op request is {bytes} bytes, more than its op takes"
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
        if self.items.is_empty() || self.items.len() > request_caps(&self.op_id).0 {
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
        if self.results.len() > MAX_WRITE_ITEMS {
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
/// [`MAX_OP_REQUEST_BYTES`] ([`MAX_WRITE_REQUEST_BYTES`] for
/// `drawing.write@1`) is refused. The host checks this when a request
/// arrives, because the transport accepts messages far larger than a frame
/// and decodes a whole message before this can run.
pub fn request_size(request: &OpRequest) -> Result<usize, OpFrameError> {
    request.check_shape()?;
    let bytes = bincode::serialize(request).map_err(|e| OpFrameError::Decode(e.to_string()))?;
    if bytes.len() > request_caps(&request.op_id).1 {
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

/// Decodes an op request, refusing bytes above what its op takes and a frame
/// that breaks the shape rules.
pub fn decode_op_request(bytes: &[u8]) -> Result<OpRequest, OpFrameError> {
    let request: OpRequest =
        decode_bytes(bytes, MAX_WRITE_REQUEST_BYTES, OpFrameError::RequestTooLarge)?;
    if bytes.len() > request_caps(&request.op_id).1 {
        return Err(OpFrameError::RequestTooLarge(bytes.len()));
    }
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
    /// Items per request, at most [`MAX_OP_ITEMS`]; [`MAX_WRITE_ITEMS`] for
    /// `drawing.write@1`.
    pub max_items: u32,
    /// JSON text per item, at most [`MAX_OP_JSON_BYTES`].
    pub max_item_json_bytes: u32,
    /// Encoded bytes per request, at most [`MAX_OP_REQUEST_BYTES`];
    /// [`MAX_WRITE_REQUEST_BYTES`] for `drawing.write@1`.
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

/// The ops every host serves: the catalog read, the plugin's own command
/// read, the kind-catalog read, the three bounded reads, the aggregate and
/// dependents reads, the kind listing read, the read of a solid's boundary
/// (API v82), and the create, update and
/// delete ops, followed by the read-grant control and the provisional
/// preview ops (S09 part 3: stage and stage_discard, effect Stage).
/// `OP_CATALOG` is answered statelessly by [`invoke_builtin`]; the document-
/// data ops are served by the host's kind registry and reads, which apply
/// the same registry rules through [`check_registry_rules`]. The reads
/// declare the shared scan cap ([`MAX_ROWS_EXAMINED`]); the catalog reads
/// are host metadata and read no document rows, so they declare none; the
/// delete op declares the same cap for the scan of the point groups that
/// list a point, which it runs before a removal, and the update op
/// declares none — its checks scan the point database and the point-group
/// records they compare names and member numbers against. The read-grant
/// op reads no document rows either; it writes the host's grant ledger.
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
        // API v82: the boundary of a solid.
        OpDescriptor {
            op_id: OP_SOLID_BOUNDARY,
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
        // S07: the plugin's own command read. Host metadata again, so it
        // declares no scan cap; the host answers it from the calling
        // plugin's parsed declarations.
        OpDescriptor {
            op_id: OP_COMMANDS,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: OP_READ_GRANT,
            effect: OpEffect::Control,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        // S09 part 3: the provisional previews. Staging touches no
        // document data, so it declares no scan cap, takes no undo
        // settings (a Stage op opens no step), and applies all of its
        // items or none.
        OpDescriptor {
            op_id: OP_STAGE,
            effect: OpEffect::Stage,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: OP_STAGE_DISCARD,
            effect: OpEffect::Stage,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        // API v89: graphics shown with existing objects, display state as well.
        OpDescriptor {
            op_id: OP_GRAPHICS_SET,
            effect: OpEffect::Stage,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: OP_GRAPHICS_CLEAR,
            effect: OpEffect::Stage,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        // API v90: the drawing's objects and layers in the contract's own types.
        OpDescriptor {
            op_id: crate::drawing::OP_DRAWING_READ,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: crate::drawing::OP_DRAWING_LAYERS,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: crate::drawing::OP_DRAWING_WRITE,
            effect: OpEffect::Mutate,
            best_effort: false,
            max_items: MAX_WRITE_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_WRITE_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        // API v91: the drawing's records.
        OpDescriptor {
            op_id: crate::drawing::OP_DRAWING_RECORDS,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        // API v104: the last whole-object edits, and a plugin's word that it is done.
        OpDescriptor {
            op_id: crate::drawing::OP_DRAWING_EDITS,
            effect: OpEffect::Read,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        OpDescriptor {
            op_id: crate::drawing::OP_DRAWING_DRAWN,
            effect: OpEffect::Stage,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
        // API v112: what a plugin says of objects while the drawing is open.
        OpDescriptor {
            op_id: crate::drawing::OP_DRAWING_MARKS,
            effect: OpEffect::Stage,
            best_effort: false,
            max_items: MAX_OP_ITEMS as u32,
            max_item_json_bytes: MAX_OP_JSON_BYTES as u32,
            max_request_bytes: MAX_OP_REQUEST_BYTES as u32,
            max_response_bytes: MAX_OP_RESPONSE_BYTES as u32,
            max_rows_examined: None,
        },
    ]
}

/// Finds an op of the catalog by id.
pub fn find_op(op_id: &str) -> Option<&'static OpDescriptor> {
    builtin_ops().iter().find(|op| op.op_id == op_id)
}

/// The JSON text of the catalog: the ops and the host's read-grant maxima.
pub fn catalog_json() -> String {
    let ops: Vec<serde_json::Value> = builtin_ops().iter().map(OpDescriptor::summary).collect();
    serde_json::to_string(&serde_json::json!({
        "ops": ops,
        "read_grant": {
            "max_rows": READ_GRANT_MAX_ROWS,
            "max_bytes": READ_GRANT_MAX_BYTES,
            "max_window_ms": READ_GRANT_MAX_WINDOW_MS,
        },
    }))
    .unwrap_or_else(|_| "{}".to_owned())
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

/// The kind of one declared command (plan 4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclaredCommandKind {
    /// The plugin carries the command out itself: a ribbon entry sends it
    /// through the existing dispatch, exactly as today.
    Command,
    /// The command is one operation of the host registry: the host runs the
    /// op under the declaring plugin's identity, validating the arguments
    /// against the command's schema.
    HostOp,
    /// (API v54, stage S04) The command carries a recipe the host runs on
    /// resident data, without the plugin process taking part: the plan is
    /// read once at registration (the recipe's own limits, the kinds and the
    /// capabilities and the paths beside the host's field catalog), and the
    /// run goes through the same registry validation, capabilities and
    /// provider operations as direct requests, in one undo step.
    Recipe,
}

impl DeclaredCommandKind {
    /// The kind's name as the declarations spell it and every read reports
    /// it.
    pub fn as_str(self) -> &'static str {
        match self {
            DeclaredCommandKind::Command => "Command",
            DeclaredCommandKind::HostOp => "HostOp",
            DeclaredCommandKind::Recipe => "Recipe",
        }
    }
}

/// One command a plugin declares under the `commands` key of its
/// declarations (API v47, stage S07). Parsed and validated once when the
/// plugin loads; a command that fails validation is dropped with an error
/// line and never stops the others or the plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredCommand {
    /// Unique within the declaring plugin.
    pub id: String,
    pub title: String,
    pub kind: DeclaredCommandKind,
    /// `HostOp` only: the op id of the host registry the command runs.
    pub op: Option<String>,
    /// The JSON Schema of the command's arguments (required for `HostOp`;
    /// what a `Command` declared beside it, which the host does not use
    /// yet).
    pub input_schema: Option<serde_json::Value>,
    /// The undo label a host-side run of the command opens its step with.
    pub undo_label: String,
    /// The kind ids the command applies to (stage S07); empty means every
    /// kind. Each id was checked against the host's kind registry at load
    /// (the registry check is the parse's `known_kind` predicate), so every
    /// id here is served.
    pub applies_to: Vec<String>,
    /// Where the host places a button for the command in the ribbon, if the
    /// command declares one (stage S07). A binding that fails validation is
    /// dropped and the command stays — command line and bridge run still
    /// serve it.
    pub ribbon: Option<DeclaredRibbonBinding>,
    /// Whether the command is declared into the context menu (the quad,
    /// `"quad": true`, stage S07). The entry is offered for the kinds of
    /// `applies_to`; an empty list offers it everywhere.
    pub quad: bool,
    /// `Recipe` only (API v54, stage S04): the recipe the host runs, parsed
    /// and validated once when the plugin loaded. The declared kinds and
    /// capabilities checked every mutating step, the field catalog checked
    /// the paths the steps name, and the run's executor re-checks the same
    /// rights on the document the command runs against.
    pub recipe: Option<crate::recipe::Recipe>,
}

/// How large the host draws one declared ribbon button (plan 6.6 names
/// `"size": "large"`; the ribbon vocabulary's other plain button is the
/// small, labeled one-row tool).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclaredButtonSize {
    /// One row: icon and the command's title.
    Small,
    /// Three rows: icon, title below; full ribbon height.
    Large,
}

impl DeclaredButtonSize {
    /// The name the declarations spell and every read reports.
    pub fn as_str(self) -> &'static str {
        match self {
            DeclaredButtonSize::Small => "small",
            DeclaredButtonSize::Large => "large",
        }
    }
}

/// Where one declared command's ribbon button stands: the tab title and the
/// group title the host draws it under, in the plugin's own declared
/// commands tab. The plan's sketch (6.6) names a tab, a group id and a
/// size; per command the binding carries the same three.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredRibbonBinding {
    /// The tab title the button appears under. One plugin declares one
    /// commands tab: a binding naming another tab is dropped with a reason.
    pub tab: String,
    /// The group title the button appears under, in declaration order.
    pub group: String,
    /// The button size.
    pub size: DeclaredButtonSize,
}

/// Most kinds one `applies_to` may name (the plan gives no number; a
/// command is one gesture, and the summary-list cap of the plan is 64 —
/// this sits well under it).
pub const MAX_COMMAND_APPLIES_TO: usize = 16;
/// The capability a declaration must list for a command to carry a ribbon
/// binding (plan 6.6's capability list).
pub const CAP_UI_RIBBON: &str = "ui.ribbon@1";
/// The capability a declaration must list for a command to be declared
/// into the context menu (plan 6.6's capability list).
pub const CAP_UI_QUAD: &str = "ui.quad@1";

/// The bounded-schema limits one declared schema sits within — a command's
/// `input_schema` and a declared record schema alike: at most 10,000
/// nodes, at most 32 deep, no `$ref`-family keyword, and every `pattern`
/// at most 256 characters and free of the forms that need a backtracking
/// matcher. The law lives here once; the host's record-write gate calls
/// [`command_schema_within_limits`] too, so a command judged at
/// registration sits within the same limits every later run applies.
pub const MAX_COMMAND_SCHEMA_NODES: usize = 10_000;
/// Deepest nesting one declared schema may have (the root is level 1).
pub const MAX_COMMAND_SCHEMA_DEPTH: usize = 32;
/// Most characters of one `pattern` keyword in a declared schema.
pub const MAX_COMMAND_SCHEMA_PATTERN_CHARS: usize = 256;

/// Whether one `pattern` needs a backtracking matcher: look-around, a
/// back-reference, or an inline group form. A plain text scan; refusing one
/// of these forms is safe whatever the engine does with the rest.
fn pattern_needs_backtracking(pattern: &str) -> Option<&'static str> {
    let bytes = pattern.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if index + 1 < bytes.len() => {
                let next = bytes[index + 1];
                if next.is_ascii_digit() && next != b'0' {
                    return Some("a back-reference");
                }
                // An escaped backslash is skipped whole, so `\\1` stays a
                // literal.
                index += 2;
            }
            b'(' if pattern[index..].starts_with("(?") => {
                let rest = &pattern[index..];
                if rest.starts_with("(?=")
                    || rest.starts_with("(?!")
                    || rest.starts_with("(?<=")
                    || rest.starts_with("(?<!")
                {
                    return Some("look-around");
                }
                if rest.starts_with("(?P<") || rest.starts_with("(?&") {
                    return Some("an inline group form");
                }
                index += 2;
            }
            _ => index += 1,
        }
    }
    None
}

/// Whether a declared schema sits within the bounded-schema limits (see
/// the `MAX_COMMAND_SCHEMA_*` constants). The load-time check of a
/// command's `input_schema` and the host's record-write gate share this
/// one function, so the two declarations can never disagree.
pub fn command_schema_within_limits(schema: &serde_json::Value) -> Result<(), String> {
    fn walk(value: &serde_json::Value, depth: usize, nodes: &mut usize) -> Result<(), String> {
        *nodes += 1;
        if *nodes > MAX_COMMAND_SCHEMA_NODES {
            return Err(format!("the schema has more than {MAX_COMMAND_SCHEMA_NODES} nodes"));
        }
        if depth > MAX_COMMAND_SCHEMA_DEPTH {
            return Err(format!(
                "the schema is nested deeper than {MAX_COMMAND_SCHEMA_DEPTH} levels"
            ));
        }
        match value {
            serde_json::Value::Object(entries) => {
                for (key, child) in entries {
                    if matches!(key.as_str(), "$ref" | "$dynamicRef" | "$recursiveRef") {
                        return Err(format!(
                            "the schema uses {key}, which declared schemas may not use"
                        ));
                    }
                    if key == "pattern" {
                        if let serde_json::Value::String(pattern) = child {
                            if pattern.chars().count() > MAX_COMMAND_SCHEMA_PATTERN_CHARS {
                                return Err(format!(
                                    "a schema pattern is longer than \
                                     {MAX_COMMAND_SCHEMA_PATTERN_CHARS} characters"
                                ));
                            }
                            if let Some(what) = pattern_needs_backtracking(pattern) {
                                return Err(format!(
                                    "a schema pattern uses {what}, which needs backtracking"
                                ));
                            }
                        }
                    }
                    walk(child, depth + 1, nodes)?;
                }
                Ok(())
            }
            serde_json::Value::Array(items) => {
                for child in items {
                    walk(child, depth + 1, nodes)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    walk(schema, 1, &mut 0)
}

/// Checks that a declared schema is well-formed JSON Schema: the value
/// shape of the standard keywords. The contract crate carries no schema
/// compiler (it stays dependency-free), so this is the load-time check —
/// it refuses what the keyword types rule out (`{"type": 7}`, a
/// `required` that is not a list of names, a `properties` value that is
/// no schema); a schema that slips past it still meets the host's
/// compiler when the command runs. A boolean is a valid schema too.
fn command_schema_is_well_formed(schema: &serde_json::Value) -> Result<(), String> {
    const TYPES: [&str; 7] = [
        "array", "boolean", "integer", "number", "object", "string", "null",
    ];
    fn is_schema(value: &serde_json::Value) -> bool {
        value.is_object() || value.is_boolean()
    }
    fn walk(value: &serde_json::Value) -> Result<(), String> {
        match value {
            serde_json::Value::Object(entries) => {
                for (key, child) in entries {
                    match key.as_str() {
                        "type" => {
                            let named = |value: &serde_json::Value| {
                                value.as_str().is_some_and(|name| TYPES.contains(&name))
                            };
                            let ok =
                                named(child) || child.as_array().is_some_and(|names| {
                                    names.iter().all(named)
                                });
                            if !ok {
                                return Err(
                                    "the keyword \"type\" must be a type name or a list of \
                                     type names"
                                        .to_owned(),
                                );
                            }
                        }
                        "required" => {
                            let ok = child.as_array().is_some_and(|names| {
                                names.iter().all(|name| name.is_string())
                            });
                            if !ok {
                                return Err(
                                    "the keyword \"required\" must be a list of property names"
                                        .to_owned(),
                                );
                            }
                        }
                        "properties" | "patternProperties" => {
                            let ok = child
                                .as_object()
                                .is_some_and(|map| map.values().all(is_schema));
                            if !ok {
                                return Err(format!(
                                    "the keyword {key:?} must be an object of schemas"
                                ));
                            }
                        }
                        "items" | "additionalProperties" | "contains" | "propertyNames"
                        | "if" | "then" | "else" | "not" | "unevaluatedItems"
                        | "unevaluatedProperties" => {
                            if !is_schema(child) {
                                return Err(format!("the keyword {key:?} must be a schema"));
                            }
                        }
                        "allOf" | "anyOf" | "oneOf" | "prefixItems" => {
                            let ok =
                                child.as_array().is_some_and(|list| list.iter().all(is_schema));
                            if !ok {
                                return Err(format!(
                                    "the keyword {key:?} must be a list of schemas"
                                ));
                            }
                        }
                        "enum" => {
                            if child.as_array().map(Vec::is_empty) != Some(false) {
                                return Err(
                                    "the keyword \"enum\" must be a non-empty list".to_owned()
                                );
                            }
                        }
                        "maximum" | "minimum" | "exclusiveMaximum" | "exclusiveMinimum"
                        | "multipleOf" => {
                            if !child.is_number() {
                                return Err(format!("the keyword {key:?} must be a number"));
                            }
                        }
                        "maxLength" | "minLength" | "maxItems" | "minItems" | "maxContains"
                        | "minContains" | "maxProperties" | "minProperties"
                            if !child.is_u64() =>
                        {
                            return Err(format!(
                                "the keyword {key:?} must be a non-negative integer"
                            ));
                        }
                        _ => {}
                    }
                    walk(child)?;
                }
                Ok(())
            }
            serde_json::Value::Array(items) => {
                for child in items {
                    walk(child)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    walk(schema)
}

/// The host's answer about one field of one kind.
pub type FieldCatalog<'a> = dyn Fn(&str, &str) -> crate::recipe::RecipeFieldFact + 'a;

/// The gate the parse of one plugin's declared commands runs with (stage S07
/// read the kinds through `known_kind`; stage S04 adds the declared API major
/// and the host's field catalog, beside which a recipe's steps are checked).
pub struct DeclaredCommandGate<'a> {
    /// The API major the plugin's manifest declared. The manifest additions
    /// are gated on the new major (plan 6.6): a recipe command from a plugin
    /// that declares less is refused with the major it waits for.
    pub api_major: u32,
    /// The host's kind registry: an `applies_to` id the predicate refuses
    /// drops the command with a reason, the way an op id the registry does
    /// not serve does.
    pub known_kind: &'a dyn Fn(&str) -> bool,
    /// The host's field catalog, when the parse runs beside it. A recipe
    /// command needs it — its steps' kinds and their `entity.write.<kind>@1`
    /// capabilities and every path the steps name are checked against it at
    /// registration — and a gate without one refuses every `Recipe` command
    /// (fail-closed, the way the write ops' capability gate refuses without
    /// a declaration).
    pub field_catalog: Option<&'a FieldCatalog<'a>>,
}

impl<'a> DeclaredCommandGate<'a> {
    /// The gate every load of a plugin runs with (the host passes the same
    /// functions the declaration parse always ran with, beside the field
    /// catalog it serves recipe checks with).
    pub fn host(
        api_major: u32,
        known_kind: &'a dyn Fn(&str) -> bool,
        field_catalog: &'a dyn Fn(&str, &str) -> crate::recipe::RecipeFieldFact,
    ) -> Self {
        DeclaredCommandGate {
            api_major,
            known_kind,
            field_catalog: Some(field_catalog),
        }
    }

    /// The gate the shape-only parse runs when no field catalog sits beside
    /// it: the kinds are still checked and every `Recipe` command is refused
    /// with the reason that names what was missing.
    pub fn kinds_only(api_major: u32, known_kind: &'a dyn Fn(&str) -> bool) -> Self {
        DeclaredCommandGate {
            api_major,
            known_kind,
            field_catalog: None,
        }
    }
}

/// Parses and validates the declared commands of one plugin's declarations
/// (API v47, stage S07; the recipes of stage S04). Returns the commands that
/// passed validation plus one problem line per dropped command; the host
/// shows each line as an error for the plugin, the channel the record-write
/// gate reports its problems through. An invalid command never stops the
/// others or the plugin. A binding (ribbon or quad) that fails validation is
/// dropped with a problem line and its command stays; a command itself that
/// fails validation is dropped whole. Returns the accepted commands beside
/// the problem lines, in declaration order.
pub fn parse_declared_commands(
    declarations: &serde_json::Value,
    gate: &DeclaredCommandGate<'_>,
) -> (Vec<DeclaredCommand>, Vec<String>) {
    let mut problems = Vec::new();
    let Some(entries) = declarations.get("commands") else {
        return (Vec::new(), problems);
    };
    let Some(entries) = entries.as_array() else {
        problems.push("the commands key is not a list; every command is dropped".to_owned());
        return (Vec::new(), problems);
    };
    // The capabilities the declarations list: a ribbon or quad binding is
    // accepted only when its capability is among them (plan 6.6: every
    // extension is gated by a manifest capability). A missing or broken
    // capabilities key lists none, so it gates every binding off — the
    // fail-closed rule the write ops' capability gate follows.
    let capabilities: Vec<&str> = declarations
        .get("capabilities")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let mut commands = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        if commands.len() == MAX_COMMANDS {
            problems.push(format!(
                "more than {MAX_COMMANDS} commands are declared; the rest are dropped"
            ));
            break;
        }
        match declared_command_from(index, entry, gate, &commands, &capabilities) {
            Ok((command, binding_problems)) => {
                problems.extend(binding_problems);
                commands.push(command);
            }
            Err(problem) => problems.push(problem),
        }
    }
    (commands, problems)
}

/// Validates one `commands` entry against its kind (plan 6.6): a `HostOp`
/// names an op the host serves and carries its argument schema within the
/// declared limits, a `Command` names no op, and a `Recipe` is refused in
/// this stage. Ids must be unique within the plugin. A key the host does
/// not read is refused with a visible reason, never silently ignored.
/// The stage S07 keys are read: `applies_to` (the kinds the command
/// applies to, checked against `known_kind`), `ribbon` (the button
/// placement, gated on the `ui.ribbon@1` capability) and `quad` (the
/// context-menu entry, gated on `ui.quad@1`). Returns the command beside
/// the problems that dropped a binding but not the command; `Err` drops
/// the command whole.
fn declared_command_from(
    index: usize,
    entry: &serde_json::Value,
    gate: &DeclaredCommandGate<'_>,
    accepted: &[DeclaredCommand],
    capabilities: &[&str],
) -> Result<(DeclaredCommand, Vec<String>), String> {
    let entry = entry
        .as_object()
        .ok_or_else(|| format!("command {index} is not an object"))?;
    let text = |key: &str| {
        entry
            .get(key)
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
    };
    // The id is read before the rule over it, so a blank one is named as
    // what it is, not as a missing key (the echoed text is bounded).
    let id = match entry.get("id").and_then(|value| value.as_str()) {
        Some(id) if !id.trim().is_empty() => id,
        Some(blank) => {
            let shown: String = blank.chars().take(16).collect();
            let more = if blank.chars().count() > 16 { "…" } else { "" };
            return Err(format!(
                "command {index} has a blank \"id\" ({shown:?}{more}); an id \
                 needs visible text"
            ));
        }
        None => return Err(format!("command {index} has no usable \"id\"")),
    };
    // The keys the host reads. `applies_to`, `ribbon` and `quad` are read
    // since stage S07, `recipe` since the recipe dialect of v54; any other
    // key is refused with a visible reason, so a declaration is never
    // ignored silently.
    const READ_KEYS: [&str; 10] = [
        "id", "title", "kind", "op", "input_schema", "undo_label", "applies_to", "ribbon", "quad",
        "recipe",
    ];
    if let Some(key) = entry.keys().find(|key| !READ_KEYS.contains(&key.as_str())) {
        return Err(format!(
            "command {id:?} names the key {key:?}, which this stage does not read; \
             the key waits for a later stage (the keys read are {READ_KEYS:?})"
        ));
    }
    if id.chars().count() > MAX_OP_ID_LEN {
        return Err(format!(
            "command {index} id is longer than {MAX_OP_ID_LEN} characters"
        ));
    }
    // The id is one visible word on the surface it is run by: no control
    // characters, no line break, no path separators. The first bad
    // character is named.
    if let Some(bad) = id.chars().find(|c| {
        c.is_control() || matches!(*c, '\u{2028}' | '\u{2029}') || *c == '/' || *c == '\\'
    }) {
        return Err(format!(
            "command {id:?} id carries a character an id may not carry ({bad:?}): \
             no control characters, no line break, no path separators"
        ));
    }
    // Ids are the same in any letter case, the way the host's command
    // dispatch compares the names it runs: the second of a pair that
    // differs only in letter case is refused with both ids named.
    let id_upper = id.to_uppercase();
    if let Some(taken) = accepted
        .iter()
        .find(|command| command.id.to_uppercase() == id_upper)
    {
        return Err(format!(
            "command {index} repeats the id {id:?}: the plugin already declares \
             {:?}, and ids are the same in any letter case",
            taken.id
        ));
    }
    let title = text("title").ok_or_else(|| format!("command {id:?} has no usable \"title\""))?;
    if title.chars().count() > MAX_OP_TEXT_LEN {
        return Err(format!(
            "command {id:?} title is longer than {MAX_OP_TEXT_LEN} characters"
        ));
    }
    let undo_label =
        text("undo_label").ok_or_else(|| format!("command {id:?} has no usable \"undo_label\""))?;
    if undo_label.chars().count() > MAX_OP_TEXT_LEN {
        return Err(format!(
            "command {id:?} undo_label is longer than {MAX_OP_TEXT_LEN} characters"
        ));
    }
    let kind = match entry.get("kind").and_then(|value| value.as_str()) {
        Some("Command") => DeclaredCommandKind::Command,
        Some("HostOp") => DeclaredCommandKind::HostOp,
        Some("Recipe") => DeclaredCommandKind::Recipe,
        _ => {
            return Err(format!(
                "command {id:?} has no usable \"kind\" (Command | HostOp | Recipe)"
            ))
        }
    };
    if kind == DeclaredCommandKind::Recipe {
        // The manifest additions are gated on the new major (plan 6.6): the
        // recipe dialect arrived with v54, so a plugin that declares less
        // names it too early.
        if gate.api_major < crate::recipe::RECIPE_API_MAJOR {
            return Err(format!(
                "command {id:?} declares the kind Recipe, which the host serves from the \
                 API major {}; this plugin declares {}",
                crate::recipe::RECIPE_API_MAJOR,
                gate.api_major
            ));
        }
        // The recipe's own checks wait for the host's field catalog beside
        // the parse; without it the command is refused here, the way the
        // fail-closed gates refuse.
        if gate.field_catalog.is_none() {
            return Err(format!(
                "command {id:?} declares the kind Recipe, and validating a recipe needs \
                 the host's field catalog beside the parse; the command is refused \
                 without it"
            ));
        }
    }
    let op = match kind {
        DeclaredCommandKind::Command => {
            if entry.get("op").is_some_and(|value| !value.is_null()) {
                return Err(format!(
                    "command {id:?} is a Command kind and names no op; the plugin \
                     carries it out itself"
                ));
            }
            None
        }
        DeclaredCommandKind::Recipe => {
            // (plan 6.6) "Recipe has a recipe and no direct op".
            if entry.get("op").is_some_and(|value| !value.is_null()) {
                return Err(format!(
                    "command {id:?} is a Recipe and names no direct op; the host runs \
                     the plan the recipe carries"
                ));
            }
            None
        }
        DeclaredCommandKind::HostOp => {
            let op =
                text("op").ok_or_else(|| {
                    format!("command {id:?} is a HostOp and must name the op it runs")
                })?;
            if find_op(op).is_none() {
                return Err(format!(
                    "command {id:?} names the operation {op:?}, which this host does not serve"
                ));
            }
            Some(op.to_owned())
        }
    };
    let declared_schema = entry.get("input_schema").filter(|schema| !schema.is_null());
    let input_schema = match (kind, declared_schema) {
        (DeclaredCommandKind::Command, None) => None,
        (_, Some(schema)) if schema.is_object() => {
            command_schema_within_limits(schema).map_err(|reason| {
                format!(
                    "command {id:?} has an argument schema outside the declared limits: {reason}"
                )
            })?;
            command_schema_is_well_formed(schema).map_err(|reason| {
                format!(
                    "command {id:?} has an argument schema that is not a valid \
                     JSON Schema: {reason}"
                )
            })?;
            Some(schema.clone())
        }
        (DeclaredCommandKind::HostOp | DeclaredCommandKind::Recipe, _) => {
            return Err(format!(
                "command {id:?} needs \"input_schema\": an object schema of its arguments"
            ));
        }
        (DeclaredCommandKind::Command, _) => {
            return Err(format!(
                "command {id:?} \"input_schema\" must be an object schema"
            ));
        }
    };
    // The kinds the command applies to (stage S07). A list that fails any
    // rule drops the command whole: the filter is the command's identity,
    // and a command that would run everywhere because its filter did not
    // parse would fail open. Empty (or the key absent) means every kind.
    let applies_to = match entry.get("applies_to") {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(list @ serde_json::Value::Array(_)) => {
            let list = list.as_array().expect("checked above");
            if list.len() > MAX_COMMAND_APPLIES_TO {
                return Err(format!(
                    "command {id:?} applies to more than {MAX_COMMAND_APPLIES_TO} kinds"
                ));
            }
            let mut kinds = Vec::with_capacity(list.len());
            for item in list {
                let kind = item.as_str().filter(|kind| !kind.trim().is_empty()).ok_or_else(
                    || format!("command {id:?} applies_to carries an entry that is not a usable kind id"),
                )?;
                if kind.chars().count() > MAX_OP_ID_LEN {
                    return Err(format!(
                        "command {id:?} applies_to carries a kind id longer than \
                         {MAX_OP_ID_LEN} characters"
                    ));
                }
                if let Some(bad) = kind
                    .chars()
                    .find(|c| c.is_control() || matches!(*c, '\u{2028}' | '\u{2029}'))
                {
                    return Err(format!(
                        "command {id:?} applies_to carries a kind id with a character an id \
                         may not carry ({bad:?})"
                    ));
                }
                if kinds.iter().any(|declared| declared == kind) {
                    return Err(format!(
                        "command {id:?} applies_to names the kind {kind:?} twice"
                    ));
                }
                if !(gate.known_kind)(kind) {
                    return Err(format!(
                        "command {id:?} applies_to names the kind {kind:?}, which this host \
                         does not serve"
                    ));
                }
                kinds.push(kind.to_owned());
            }
            kinds
        }
        Some(_) => {
            return Err(format!(
                "command {id:?} \"applies_to\" is a list of kind ids"
            ));
        }
    };
    // A binding that fails validation is dropped and its command stays:
    // the command line and the bridge run still serve the command.
    let mut binding_problems = Vec::new();
    let drop_binding = |reason: String, problems: &mut Vec<String>| {
        problems.push(format!("command {id:?}: {reason} (the command stays, without the \
                               placement)"));
    };
    // The ribbon button placement (stage S07): a tab title, a group title
    // and the button size, gated on the ui.ribbon@1 capability. One
    // commands tab per plugin: the first accepted binding names it, a
    // binding naming another tab is dropped.
    let ribbon = match entry.get("ribbon") {
        None | Some(serde_json::Value::Null) => None,
        Some(binding) => {
            if !capabilities.contains(&CAP_UI_RIBBON) {
                drop_binding(
                    format!(
                        "the declarations do not list the capability {CAP_UI_RIBBON:?}, so the \
                         ribbon binding is not accepted"
                    ),
                    &mut binding_problems,
                );
                None
            } else {
                match DeclaredRibbonBinding::from_declaration(binding) {
                    Ok(binding) => {
                        let declared_tab = accepted.iter().find_map(|command| {
                            command.ribbon.as_ref().map(|binding| binding.tab.as_str())
                        });
                        if let Some(tab) = declared_tab {
                            if tab != binding.tab {
                                drop_binding(
                                    format!(
                                        "the ribbon binding names the tab {:?}, but the plugin \
                                         already declares its commands tab {:?}: one plugin \
                                         declares one commands tab",
                                        binding.tab, tab
                                    ),
                                    &mut binding_problems,
                                );
                                None
                            } else {
                                Some(binding)
                            }
                        } else {
                            Some(binding)
                        }
                    }
                    Err(reason) => {
                        drop_binding(reason, &mut binding_problems);
                        None
                    }
                }
            }
        }
    };
    // The recipe (API v54, stage S04): parsed against the dialect with the
    // command's own argument schema beside it, then every mutating step's
    // kind and every path its steps name against the host's registries.
    // Registration refuses here; the executor re-checks the same rights on
    // the document the recipe runs against.
    let recipe = if kind == DeclaredCommandKind::Recipe {
        let value = entry
            .get("recipe")
            .filter(|value| !value.is_null())
            .ok_or_else(|| {
                format!("command {id:?} is a Recipe and carries \"recipe\": the plan it runs")
            })?;
        let parsed = crate::recipe::Recipe::parse(value, input_schema.as_ref()).map_err(|reason| {
            format!("command {id:?} carries a recipe outside the dialect: {reason}")
        })?;
        check_recipe_at_registration(id, &parsed, gate, capabilities)?;
        Some(parsed)
    } else {
        None
    };
    // The context-menu (quad) entry (stage S07): `"quad": true`, gated on
    // the ui.quad@1 capability. The entry is offered for the kinds of
    // `applies_to`.
    let quad = match entry.get("quad") {
        None | Some(serde_json::Value::Null) | Some(serde_json::Value::Bool(false)) => false,
        Some(serde_json::Value::Bool(true)) => {
            if capabilities.contains(&CAP_UI_QUAD) {
                true
            } else {
                drop_binding(
                    format!(
                        "the declarations do not list the capability {CAP_UI_QUAD:?}, so the \
                         context-menu entry is not accepted"
                    ),
                    &mut binding_problems,
                );
                false
            }
        }
        Some(other) => {
            let reason = if other.is_object() {
                "\"quad\" takes no keys: declare it as true (the entry is offered for the \
                 kinds of applies_to)"
                    .to_owned()
            } else {
                "\"quad\" is true or false".to_owned()
            };
            drop_binding(reason, &mut binding_problems);
            false
        }
    };
    Ok((
        DeclaredCommand {
            id: id.to_owned(),
            title: title.to_owned(),
            kind,
            op,
            input_schema,
            undo_label: undo_label.to_owned(),
            applies_to,
            ribbon,
            quad,
            recipe,
        },
        binding_problems,
    ))
}

/// The recipe's checks a registration runs beside the dialect's own
/// (API v54, stage S04): every mutating step's kind against the host's kind
/// registry and the plugin's own declared `entity.write.<kind>@1`
/// capabilities, and every path the steps name against the host's field
/// catalog — an unknown path, a host-assigned field, a read-only target and
/// a select whose rows no listed collection carries are refused here (P13).
/// A `Delete` step names no kind of its own, so its rights are checked for
/// the object its resolved reference answers at run time.
fn check_recipe_at_registration(
    command_id: &str,
    recipe: &crate::recipe::Recipe,
    gate: &DeclaredCommandGate<'_>,
    capabilities: &[&str],
) -> Result<(), String> {
    let field_catalog = gate.field_catalog.expect("the Recipe kind checked it");
    // The recipe's own refusal per step, naming both the step and the
    // command.
    let at = |index: usize, reason: String| -> Result<(), String> {
        Err(format!(
            "command {command_id:?}'s recipe step {index} is refused: {reason}"
        ))
    };
    for (index, step) in recipe.steps().iter().enumerate() {
        if let Some(kind) = step.target_kind() {
            if !(gate.known_kind)(kind) {
                return at(index, format!("addresses the kind {kind:?}, which this host does not serve"));
            }
            let capability = format!("entity.write.{kind}@1");
            if !capabilities.contains(&capability.as_str()) {
                return at(
                    index,
                    format!(
                        "writes the kind {kind:?}; the declarations list no \
                         {capability:?} for it"
                    ),
                );
            }
        }
        match step {
            crate::recipe::RecipeStep::Set { kind, path, .. } => {
                if let Some(reason) = recipe_write_field_reason(field_catalog, kind, path) {
                    return at(index, reason);
                }
            }
            crate::recipe::RecipeStep::SetWhere {
                kind,
                select,
                set,
                ..
            } => {
                if let Some(reason) = recipe_row_source_reason(field_catalog, kind, &select.path) {
                    return at(index, reason);
                }
                if let Some(reason) = recipe_row_form_value_reason(step) {
                    return at(index, reason);
                }
                let _ = set;
            }
            crate::recipe::RecipeStep::InsertRows {
                kind,
                path,
                value,
                ..
            } => {
                if let Some(reason) = recipe_row_collection_reason(field_catalog, kind, path) {
                    return at(index, reason);
                }
                if let Some(reason) = recipe_row_form_value_reason(step) {
                    return at(index, reason);
                }
                let _ = value;
            }
            crate::recipe::RecipeStep::RemoveRows { kind, path, select, .. } => {
                if let Some(reason) = recipe_row_source_reason(field_catalog, kind, &select.path) {
                    return at(index, reason);
                }
                if let Some(reason) = recipe_row_collection_reason(field_catalog, kind, path) {
                    return at(index, reason);
                }
                if let Some(source) = field_catalog(kind, &select.path).row_source.as_ref() {
                    if source != path {
                        return at(
                            index,
                            format!(
                                "the where's field walks the rows of {source:?} while the \
                                 step names the collection {path:?}; a step removes \
                                 through the one collection it names"
                            ),
                        );
                    }
                }
                if let Some(reason) = recipe_row_form_value_reason(step) {
                    return at(index, reason);
                }
            }
            crate::recipe::RecipeStep::Create { .. } | crate::recipe::RecipeStep::Delete { .. } => {}
        }
    }
    Ok(())
}

/// The reason a registration refuses a row form's own values, when they
/// reference a step's declared result: the plan's selection runs against the
/// recipe's own arguments, before any step applies.
fn recipe_row_form_value_reason(step: &crate::recipe::RecipeStep) -> Option<String> {
    let refers = match step {
        crate::recipe::RecipeStep::SetWhere { select, set, .. } => {
            select.eq.iter().chain(&select.gte).chain(&select.lte).any(
                |value| value.references_steps(),
            ) || set.value.references_steps()
        }
        crate::recipe::RecipeStep::InsertRows { value, .. } => value.references_steps(),
        crate::recipe::RecipeStep::RemoveRows { select, .. } => select
            .eq
            .iter()
            .chain(&select.gte)
            .chain(&select.lte)
            .any(|value| value.references_steps()),
        _ => false,
    };
    refers.then(|| {
        "the row form's own values resolve from the arguments only; the plan's selection \
         runs before any step applies, so it cannot read a step's result"
            .to_owned()
    })
}

/// The reason a registration refuses one Set step's write path, when the
/// kind's field catalog refuses it.
fn recipe_write_field_reason(
    field_catalog: &dyn Fn(&str, &str) -> crate::recipe::RecipeFieldFact,
    kind: &str,
    path: &str,
) -> Option<String> {
    let fact = field_catalog(kind, path);
    if !fact.known {
        return Some(format!(
            "the path {path:?} is not a field the kind {kind:?}'s catalog lists — an \
             unknown path is refused at registration (P13)"
        ));
    }
    if fact.host_assigned {
        return Some(format!(
            "the path {path:?} names a field the host assigns; a recipe's writes target \
             no host-assigned field, the boundary's own rule (B5)"
        ));
    }
    if !fact.writable {
        return Some(format!(
            "the kind {kind:?}'s catalog marks {path:?} read-only; the catalog decides \
             which fields a recipe writes"
        ));
    }
    None
}

/// The reason a registration refuses one step's child-row collection path,
/// when the kind's field catalog refuses it.
fn recipe_row_collection_reason(
    field_catalog: &dyn Fn(&str, &str) -> crate::recipe::RecipeFieldFact,
    kind: &str,
    path: &str,
) -> Option<String> {
    let fact = field_catalog(kind, path);
    if !fact.known {
        return Some(format!(
            "the path {path:?} is not a child-row collection the kind {kind:?}'s catalog \
             lists — an unknown path is refused at registration (P13)"
        ));
    }
    if !fact.sequence {
        return Some(format!(
            "the path {path:?} names a field of kind {kind:?}, not the child-row \
             collection a recipe's row steps walk"
        ));
    }
    if !fact.writable {
        return Some(format!(
            "the kind {kind:?}'s catalog marks the collection {path:?} read-only; the \
             catalog decides which collections a recipe's rows write"
        ));
    }
    None
}

/// The reason a registration refuses the field a where selects rows at, when
/// the catalog serves no row source under it.
fn recipe_row_source_reason(
    field_catalog: &dyn Fn(&str, &str) -> crate::recipe::RecipeFieldFact,
    kind: &str,
    path: &str,
) -> Option<String> {
    let fact = field_catalog(kind, path);
    match &fact.row_source {
        Some(source) => {
            let collection = field_catalog(kind, source);
            if !collection.writable {
                return Some(format!(
                    "the kind {kind:?}'s catalog marks the collection {source:?} read-only; \
                     a recipe's rows write only under the collections the catalog marks \
                     writable"
                ));
            }
            if !collection.sequence {
                return Some(format!(
                    "the walk for the field {path:?} resolved to {source:?}, which the \
                     kind {kind:?}'s catalog does not carry as a child-row collection"
                ));
            }
            None
        }
        None => Some(format!(
            "the where's field {path:?} walks the rows of no child-row collection the \
             kind {kind:?}'s catalog lists; an unknown path is refused at registration (P13)"
        )),
    }
}

impl DeclaredRibbonBinding {
    /// Reads one `ribbon` binding value: an object with the tab and group
    /// titles and the optional size. Bounded, character-counted text with
    /// no control characters; an unknown key is refused with its name.
    fn from_declaration(value: &serde_json::Value) -> Result<Self, String> {
        const READ_KEYS: [&str; 3] = ["tab", "group", "size"];
        let entry = value
            .as_object()
            .ok_or_else(|| "\"ribbon\" is an object with \"tab\" and \"group\"".to_owned())?;
        if let Some(key) = entry.keys().find(|key| !READ_KEYS.contains(&key.as_str())) {
            return Err(format!(
                "the ribbon binding names the key {key:?}, which is not read (the keys read \
                 are {READ_KEYS:?})"
            ));
        }
        let text = |key: &str| -> Result<String, String> {
            let text = entry
                .get(key)
                .and_then(serde_json::Value::as_str)
                .filter(|text| !text.trim().is_empty())
                .ok_or_else(|| format!("the ribbon binding needs a usable {key:?} title"))?;
            if text.chars().count() > MAX_OP_TEXT_LEN {
                return Err(format!(
                    "the ribbon binding {key:?} title is longer than {MAX_OP_TEXT_LEN} \
                     characters"
                ));
            }
            if let Some(bad) = text
                .chars()
                .find(|c| c.is_control() || matches!(*c, '\u{2028}' | '\u{2029}'))
            {
                return Err(format!(
                    "the ribbon binding {key:?} title carries a character a title may not \
                     carry ({bad:?}): no control characters, no line break"
                ));
            }
            Ok(text.to_owned())
        };
        let tab = text("tab")?;
        let group = text("group")?;
        let size = match entry.get("size") {
            None | Some(serde_json::Value::Null) => DeclaredButtonSize::Small,
            Some(serde_json::Value::String(size)) if size == "small" => DeclaredButtonSize::Small,
            Some(serde_json::Value::String(size)) if size == "large" => DeclaredButtonSize::Large,
            Some(_) => {
                return Err(
                    "the ribbon binding \"size\" is \"small\" or \"large\"".to_owned()
                );
            }
        };
        Ok(DeclaredRibbonBinding { tab, group, size })
    }
}

/// One declared command as the reads report it.
pub fn declared_command_json(command: &DeclaredCommand) -> serde_json::Value {
    serde_json::json!({
        "id": command.id,
        "title": command.title,
        "kind": command.kind.as_str(),
        "op": command.op,
        "input_schema": command.input_schema,
        "undo_label": command.undo_label,
        "applies_to": command.applies_to,
        "ribbon": command.ribbon.as_ref().map(|binding| serde_json::json!({
            "tab": binding.tab,
            "group": binding.group,
            "size": binding.size.as_str(),
        })),
        "quad": command.quad,
        "recipe_steps": command.recipe.as_ref().map(|recipe| recipe.len()),
    })
}

/// One item of the commands read: the item takes no arguments, so an
/// argument that is not a JSON object is refused, and every argument key
/// is an unknown key — one field error names it (at most
/// [`MAX_OP_FIELD_ERRORS`]), the way the document reads refuse keys they
/// do not take.
fn commands_item_outcome(item: &OpItem, summary_json: &str) -> OpItemOutcome {
    let args: serde_json::Value = match serde_json::from_str(&item.args_json) {
        Ok(args @ serde_json::Value::Object(_)) => args,
        _ => {
            return OpItemOutcome::Rejected {
                code: clip_text("InvalidRequest"),
                message: clip_text("the item's arguments are not a JSON object"),
                field_errors: Vec::new(),
            };
        }
    };
    let field_errors: Vec<OpFieldError> = args
        .as_object()
        .expect("the arguments are an object")
        .keys()
        .take(MAX_OP_FIELD_ERRORS)
        .map(|key| OpFieldError {
            path: clip_text(&format!("/{key}")),
            code: clip_text("UnknownKey"),
            message: clip_text("the op takes no such argument"),
        })
        .collect();
    if field_errors.is_empty() {
        return OpItemOutcome::Applied {
            summary_json: summary_json.to_owned(),
        };
    }
    OpItemOutcome::Rejected {
        code: clip_text("InvalidRequest"),
        message: clip_text("the commands read takes no argument keys"),
        field_errors,
    }
}

/// Serves a well-formed `ops.commands@1` request for one plugin's parsed
/// commands: the registry rules first (the rules the catalog read follows),
/// then one applied item per request item, each carrying the list as JSON
/// text. An item with arguments the read does not take is refused per item.
/// `Err` refuses the request as a whole.
pub fn commands_response(
    plugin_id: &str,
    commands: &[DeclaredCommand],
    request: &OpRequest,
) -> Result<OpResponse, String> {
    match check_registry_rules(request) {
        Ok(None) => {}
        Ok(Some(refusal)) => return Ok(refusal),
        Err(message) => return Err(message),
    }
    let summary = serde_json::json!({
        "plugin": plugin_id,
        "commands": commands.iter().map(declared_command_json).collect::<Vec<_>>(),
    });
    let summary_json = serde_json::to_string(&summary).unwrap_or_else(|_| "{}".to_owned());
    Ok(OpResponse {
        request_id: request.request_id,
        results: request
            .items
            .iter()
            .map(|item| OpItemResult {
                item_id: item.item_id,
                outcome: commands_item_outcome(item, &summary_json),
            })
            .collect(),
        undo_step: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A parse with one caller's kind predicate, beside no field catalog —
    /// every `Recipe` command refuses (fail-closed), as the kind-only gate
    /// must.
    fn gate_parse(
        declarations: &serde_json::Value,
        known: &dyn Fn(&str) -> bool,
    ) -> (Vec<DeclaredCommand>, Vec<String>) {
        parse_declared_commands(
            declarations,
            &DeclaredCommandGate::kinds_only(crate::manifest::API_VERSION, known),
        )
    }

    /// The parse with a kind registry that serves every id — the shape the
    /// pre-S07 tests were written against. The registry-aware tests below
    /// call [`parse_declared_commands`] with their own predicate.
    fn parse(declarations: &serde_json::Value) -> (Vec<DeclaredCommand>, Vec<String>) {
        let known = |_: &str| true;
        gate_parse(declarations, &known)
    }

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
        let big = vec![0u8; MAX_WRITE_REQUEST_BYTES + 1];
        match decode_op_request(&big) {
            Err(OpFrameError::RequestTooLarge(bytes)) => {
                assert_eq!(bytes, MAX_WRITE_REQUEST_BYTES + 1);
            }
            other => panic!("expected RequestTooLarge, got {other:?}"),
        }
        // What `drawing.write@1` may send, another op may not.
        let mut request = request_of((0..5).map(|id| item_with(id, MAX_OP_JSON_BYTES)).collect());
        let bytes = bincode::serialize(&request).unwrap();
        assert!(matches!(
            decode_op_request(&bytes),
            Err(OpFrameError::RequestTooLarge(_))
        ));
        request.op_id = crate::drawing::OP_DRAWING_WRITE.to_owned();
        let bytes = encode_op_request(&request).unwrap();
        assert_eq!(decode_op_request(&bytes).unwrap(), request);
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
        // S03d kind listing, the S05a create op and the S05b update and
        // delete ops follow it, S07 appends the plugin's own command
        // read, the S03d read-grant control follows, and the S09
        // provisional preview ops close the list.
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
                OP_SOLID_BOUNDARY,
                OP_CREATE,
                OP_UPDATE,
                OP_DELETE,
                OP_COMMANDS,
                OP_READ_GRANT,
                OP_STAGE,
                OP_STAGE_DISCARD,
                OP_GRAPHICS_SET,
                OP_GRAPHICS_CLEAR,
                crate::drawing::OP_DRAWING_READ,
                crate::drawing::OP_DRAWING_LAYERS,
                crate::drawing::OP_DRAWING_WRITE,
                crate::drawing::OP_DRAWING_RECORDS,
                crate::drawing::OP_DRAWING_EDITS,
                crate::drawing::OP_DRAWING_DRAWN,
                crate::drawing::OP_DRAWING_MARKS
            ]
        );
    }

    /// The read-grant op is the registry's control entry: it accepts no
    /// undo and no best-effort request (the rules every non-mutating op
    /// follows), reads no document rows, and the catalog advertises the
    /// host's row, byte and window maxima for it. The stateless builtin
    /// invoker lists it but does not serve it — the host serves it from
    /// its grant ledger.
    #[test]
    fn read_grant_op_is_listed_as_the_control_entry() {
        let listed = catalog_json();
        assert!(listed.contains("\"op_id\":\"entity.read_grant@1\""));
        let op = find_op(OP_READ_GRANT).expect("read_grant is registered");
        assert_eq!(op.effect, OpEffect::Control);
        assert!(!op.effect.accepts_undo());
        assert!(!op.best_effort);
        assert_eq!(op.max_items, MAX_OP_ITEMS as u32);
        assert_eq!(op.max_item_json_bytes, MAX_OP_JSON_BYTES as u32);
        assert_eq!(op.max_request_bytes, MAX_OP_REQUEST_BYTES as u32);
        assert_eq!(op.max_response_bytes, MAX_OP_RESPONSE_BYTES as u32);
        assert_eq!(op.max_rows_examined, None);
        let mut request = OpRequest::new(14, OP_READ_GRANT, 1, "{}".to_owned());
        request.undo = Some(OpUndo {
            label: "grant".to_owned(),
            mode: OpUndoMode::Auto,
        });
        let refusal = check_registry_rules(&request)
            .unwrap()
            .expect("a per-item refusal");
        assert!(matches!(
            &refusal.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"
        ));
        request.undo = None;
        request.apply = OpApply::BestEffort;
        let refusal = check_registry_rules(&request)
            .unwrap()
            .expect("a per-item refusal");
        assert!(matches!(
            &refusal.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "BestEffortNotAllowed"
        ));
        request.apply = OpApply::AllOrNothing;
        assert!(check_registry_rules(&request).unwrap().is_none());
        assert!(invoke_builtin(&request)
            .unwrap_err()
            .contains("not implemented"));
        // The catalog advertises the host's maxima, and the boundary keeps
        // them honest: a grant can never exceed the at-most values.
        assert!(listed.contains("\"read_grant\""));
        assert_eq!(READ_GRANT_MAX_ROWS, 1_000_000);
        assert_eq!(READ_GRANT_MAX_BYTES, 64 * 1024 * 1024);
        assert_eq!(READ_GRANT_MAX_WINDOW_MS, 3_600_000);
        let advertised: serde_json::Value = serde_json::from_str(&listed).unwrap();
        assert_eq!(advertised["read_grant"]["max_rows"], READ_GRANT_MAX_ROWS);
        assert_eq!(advertised["read_grant"]["max_bytes"], READ_GRANT_MAX_BYTES);
        assert_eq!(
            advertised["read_grant"]["max_window_ms"],
            READ_GRANT_MAX_WINDOW_MS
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
        for op_id in [OP_GET, OP_PAGE, OP_RESOLVE, OP_SOLID_BOUNDARY] {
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
        for op_id in [OP_GET, OP_PAGE, OP_RESOLVE, OP_SOLID_BOUNDARY] {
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
        assert!(check_registry_rules(&describe).unwrap().is_none());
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

    // ── S07: declared commands ────────────────────────────────────────────

    /// A valid `commands` list parses whole: a `HostOp` keeps its op and
    /// schema, a `Command` neither, and no problem is reported.
    #[test]
    fn declared_commands_parse_a_valid_list() {
        let declarations = serde_json::json!({
            "commands": [
                {
                    "id": "cvifc.make_point", "title": "Make point",
                    "kind": "HostOp", "op": "entity.create@1",
                    "input_schema": {
                        "type": "object",
                        "properties": { "kind": { "type": "string" } },
                        "required": ["kind"]
                    },
                    "undo_label": "Plugin point"
                },
                {
                    "id": "cvifc.adjust", "title": "Adjust",
                    "kind": "Command", "undo_label": "Adjust"
                }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].kind, DeclaredCommandKind::HostOp);
        assert_eq!(commands[0].op.as_deref(), Some("entity.create@1"));
        assert_eq!(commands[0].undo_label, "Plugin point");
        assert!(commands[0].input_schema.is_some());
        assert_eq!(commands[1].kind, DeclaredCommandKind::Command);
        assert_eq!(commands[1].op, None);
        assert_eq!(commands[1].input_schema, None);
    }

    /// A duplicate id drops the later command with a problem line; the
    /// first one stands.
    #[test]
    fn declared_commands_drop_a_duplicate_id() {
        let declarations = serde_json::json!({
            "commands": [
                { "id": "cvifc.one", "title": "One", "kind": "Command",
                  "undo_label": "One" },
                { "id": "cvifc.one", "title": "Again", "kind": "Command",
                  "undo_label": "Again" }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].title, "One");
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("cvifc.one"), "{problems:?}");
        assert!(problems[0].contains("repeats"), "{problems:?}");
    }

    /// An id is one visible word: a command whose id carries a control
    /// character, a line break, a path separator, or is blank, is dropped
    /// with a problem naming it — and a multi-byte id stands beside them.
    #[test]
    fn declared_commands_drop_an_id_that_is_no_whole_word() {
        let declarations = serde_json::json!({
            "commands": [
                { "id": "cvifc.гут", "title": "Gut", "kind": "Command",
                  "undo_label": "Gut" },
                { "id": "cvifc.back\u{7}space", "title": "Bell",
                  "kind": "Command", "undo_label": "Bell" },
                { "id": "cvifc.line\nbreak", "title": "Line",
                  "kind": "Command", "undo_label": "Line" },
                { "id": "cvifc.path/slash", "title": "Slash",
                  "kind": "Command", "undo_label": "Slash" },
                { "id": "cvifc.path\\back", "title": "Back",
                  "kind": "Command", "undo_label": "Back" },
                { "id": "   ", "title": "Blank", "kind": "Command",
                  "undo_label": "Blank" }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 1, "only the multi-byte id stands");
        assert_eq!(commands[0].id, "cvifc.гут");
        assert_eq!(problems.len(), 5, "{problems:?}");
        assert!(problems[0].contains("cvifc.back"), "{problems:?}");
        assert!(problems[0].contains("control"), "{problems:?}");
        assert!(problems[1].contains(r"cvifc.line\nbreak"), "{problems:?}");
        assert!(problems[1].contains("line break"), "{problems:?}");
        assert!(problems[2].contains("cvifc.path/slash"), "{problems:?}");
        assert!(problems[2].contains("path separators"), "{problems:?}");
        assert!(problems[3].contains(r"cvifc.path\\back"), "{problems:?}");
        assert!(problems[4].contains("blank"), "{problems:?}");
    }

    /// Two commands whose ids differ only in letter case are not both
    /// kept: the second is refused with both ids named (the host's
    /// dispatch compares the names it runs in any case), and a multi-byte
    /// id stands beside them.
    #[test]
    fn declared_commands_drop_an_id_repeated_in_any_letter_case() {
        let declarations = serde_json::json!({
            "commands": [
                { "id": "cvifc.make", "title": "Make", "kind": "Command",
                  "undo_label": "Make" },
                { "id": "CVIFC.MAKE", "title": "Again", "kind": "Command",
                  "undo_label": "Again" },
                { "id": "cvifc.цифра", "title": "Digit", "kind": "Command",
                  "undo_label": "Digit" }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 2, "the case-only repeat is dropped");
        assert_eq!(commands[1].id, "cvifc.цифра");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("cvifc.make"), "{problems:?}");
        assert!(problems[0].contains("CVIFC.MAKE"), "{problems:?}");
        assert!(problems[0].contains("letter case"), "{problems:?}");
    }

    /// The case comparison is over the uppercase forms of the whole ids,
    /// the way the host's dispatch compares the names it runs, so it
    /// reaches the letters `eq_ignore_ascii_case` never leaves ASCII for:
    /// ids repeating through `é`/`É` or `д`/`Д` are refused like an ASCII
    /// repeat, while two multi-byte ids that are no case pair both stand.
    #[test]
    fn declared_commands_drop_an_id_repeated_in_a_non_ascii_letter_case() {
        let declarations = serde_json::json!({
            "commands": [
                { "id": "cvifc.café", "title": "Cafe", "kind": "Command",
                  "undo_label": "Cafe" },
                { "id": "cvifc.cafÉ", "title": "Again", "kind": "Command",
                  "undo_label": "Again" },
                { "id": "cvifc.мир", "title": "Peace", "kind": "Command",
                  "undo_label": "Peace" },
                { "id": "cvifc.Мир", "title": "Again", "kind": "Command",
                  "undo_label": "Again" },
                { "id": "cvifc.éè", "title": "Accents", "kind": "Command",
                  "undo_label": "Accents" },
                { "id": "cvifc.èé", "title": "Swapped", "kind": "Command",
                  "undo_label": "Swapped" }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(
            commands.len(),
            4,
            "the two case repeats drop, the accented pair stands"
        );
        assert_eq!(commands[0].id, "cvifc.café");
        assert_eq!(commands[1].id, "cvifc.мир");
        assert_eq!(commands[2].id, "cvifc.éè");
        assert_eq!(commands[3].id, "cvifc.èé");
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("cvifc.café"), "{problems:?}");
        assert!(problems[0].contains("cvifc.cafÉ"), "{problems:?}");
        assert!(problems[0].contains("letter case"), "{problems:?}");
        assert!(problems[1].contains("cvifc.мир"), "{problems:?}");
        assert!(problems[1].contains("cvifc.Мир"), "{problems:?}");
    }

    /// A `HostOp` naming an operation the host does not serve is dropped
    /// with a problem naming it.
    #[test]
    fn declared_commands_drop_an_unknown_op() {
        let declarations = serde_json::json!({
            "commands": [
                { "id": "cvifc.good", "title": "Good", "kind": "Command",
                  "undo_label": "Good" },
                { "id": "cvifc.bad", "title": "Bad", "kind": "HostOp",
                  "op": "civil.adjust_gradient@1",
                  "input_schema": { "type": "object" }, "undo_label": "Bad" }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 1, "the valid command stands");
        assert_eq!(commands[0].id, "cvifc.good");
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("cvifc.bad"), "{problems:?}");
        assert!(problems[0].contains("does not serve"), "{problems:?}");
    }

    /// An argument schema outside the declared limits drops the command:
    /// a `$ref` (references are not followed) and a schema nested past the
    /// depth cap are each refused, the way the record schemas are.
    #[test]
    fn declared_commands_drop_a_schema_over_a_limit() {
        let command = |schema: serde_json::Value| {
            parse(&serde_json::json!({
                "commands": [ { "id": "cvifc.host", "title": "Host",
                    "kind": "HostOp", "op": "entity.create@1",
                    "input_schema": schema, "undo_label": "Host" } ]
            }))
        };
        let (commands, problems) = command(serde_json::json!({
            "type": "object", "properties": { "a": { "$ref": "#" } }
        }));
        assert!(commands.is_empty());
        assert!(problems[0].contains("$ref"), "{problems:?}");
        // 34 nested `items` wrappers: past the 32-level depth cap.
        let mut schema = serde_json::json!({ "type": "string" });
        for _ in 0..34 {
            schema = serde_json::json!({ "items": schema });
        }
        let (commands, problems) = command(schema);
        assert!(commands.is_empty());
        assert!(problems[0].contains("32"), "{problems:?}");
        // A pattern needing backtracking is refused too.
        let (commands, problems) = command(serde_json::json!({
            "type": "object", "properties": { "a": { "type": "string",
            "pattern": "(?=x)" } }
        }));
        assert!(commands.is_empty());
        assert!(problems[0].contains("backtracking"), "{problems:?}");
    }

    /// The `Recipe` kind parses only beside the host's field catalog: the
    /// gate a shape-only parse runs refuses every recipe command with the
    /// reason that names what was missing (fail-closed), and its valid
    /// sibling stands.
    #[test]
    fn declared_commands_refuse_a_recipe_without_a_field_catalog() {
        let declarations = serde_json::json!({
            "commands": [
                { "id": "cvifc.zone", "title": "Speed zone", "kind": "Recipe",
                  "undo_label": "Zone" },
                { "id": "cvifc.ok", "title": "Ok", "kind": "Command",
                  "undo_label": "Ok" }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].id, "cvifc.ok");
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("Recipe"), "{problems:?}");
        assert!(problems[0].contains("field catalog"), "{problems:?}");
    }

    /// A `Command` kind naming an op is refused: the descriptor must agree
    /// with its kind (plan 6.6).
    #[test]
    fn declared_commands_refuse_a_command_kind_that_names_an_op() {
        let declarations = serde_json::json!({
            "commands": [
                { "id": "cvifc.mixed", "title": "Mixed", "kind": "Command",
                  "op": "entity.create@1", "undo_label": "Mixed" }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert!(commands.is_empty());
        assert!(problems[0].contains("names no op"), "{problems:?}");
    }

    /// A command entry with a key the host does not read is refused with a
    /// problem naming the key; its valid sibling stands. (The plan's
    /// `applies_to`, `ribbon` and `quad` are read since the S07 binding
    /// stage, so an unknown key here is one no stage has declared.)
    #[test]
    fn declared_commands_refuse_a_key_the_host_does_not_read() {
        let declarations = serde_json::json!({
            "commands": [
                { "id": "cvifc.zone", "title": "Zone", "kind": "HostOp",
                  "op": "entity.create@1", "input_schema": { "type": "object" },
                  "undo_label": "Zone", "menu": ["cogo_point"] },
                { "id": "cvifc.ok", "title": "Ok", "kind": "Command",
                  "undo_label": "Ok" }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].id, "cvifc.ok");
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("menu"), "{problems:?}");
        assert!(problems[0].contains("later stage"), "{problems:?}");
    }

    // ── S07 binding: applies_to, ribbon and quad declarations ─────────────

    /// The declarations the binding tests build on: a HostOp command with
    /// the full set of placement keys.
    fn binding_declarations(command: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "capabilities": ["entity.write.cogo_point@1", CAP_UI_RIBBON, CAP_UI_QUAD],
            "commands": [command]
        })
    }

    fn hostop_with(extra: serde_json::Value) -> serde_json::Value {
        let mut entry = serde_json::json!({
            "id": "cvifc.zone", "title": "Zone", "kind": "HostOp",
            "op": "entity.create@1", "input_schema": { "type": "object" },
            "undo_label": "Zone"
        });
        let object = entry.as_object_mut().expect("a fresh object");
        for (key, value) in extra.as_object().expect("an object of keys") {
            object.insert(key.clone(), value.clone());
        }
        entry
    }

    /// `applies_to` is read: a served kind id is kept and reported, the
    /// key's absence still parses (every older declaration), and an id the
    /// registry refuses drops the command with the reason that names the
    /// kind — the same wording an unserved op id gets.
    #[test]
    fn applies_to_is_read_and_checked_against_the_registry() {
        let known = |kind: &str| matches!(kind, "cogo_point" | "tin_surface");
        let declarations = binding_declarations(hostop_with(serde_json::json!({
            "applies_to": ["cogo_point", "tin_surface"]
        })));
        let (commands, problems) = gate_parse(&declarations, &known);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(commands[0].applies_to, vec!["cogo_point", "tin_surface"]);
        let listed = declared_command_json(&commands[0]);
        assert_eq!(listed["applies_to"][0], "cogo_point");

        let unknown = binding_declarations(hostop_with(serde_json::json!({
            "applies_to": ["cogo_point", "gradient"]
        })));
        let (commands, problems) = gate_parse(&unknown, &known);
        assert!(commands.is_empty());
        assert!(problems[0].contains("gradient"), "{problems:?}");
        assert!(problems[0].contains("which this host does not serve"), "{problems:?}");

        // Without the key at all — an older declaration — the command
        // parses and applies everywhere.
        let (commands, problems) = parse(&binding_declarations(hostop_with(serde_json::json!({}))));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(commands[0].applies_to.is_empty());
    }

    /// The `applies_to` structure rules: a count cap, no duplicates, kind
    /// ids that are bounded visible words, every entry a string. Each
    /// refusal names the rule and drops the command whole (fail-closed: a
    /// command whose filter did not parse must not run everywhere).
    #[test]
    fn applies_to_structure_rules_are_refused_with_reasons() {
        let known = |_: &str| true;
        let parse_applies = |applies: serde_json::Value| {
            gate_parse(
                &binding_declarations(hostop_with(serde_json::json!({ "applies_to": applies }))),
                &known,
            )
        };
        let over_cap: Vec<String> = (0..=MAX_COMMAND_APPLIES_TO)
            .map(|index| format!("kind{index}"))
            .collect();
        let (commands, problems) = parse_applies(serde_json::json!(over_cap));
        assert!(commands.is_empty());
        assert!(
            problems[0].contains(&MAX_COMMAND_APPLIES_TO.to_string()),
            "{problems:?}"
        );
        let (commands, problems) =
            parse_applies(serde_json::json!(["cogo_point", "cogo_point"]));
        assert!(commands.is_empty());
        assert!(problems[0].contains("twice"), "{problems:?}");
        let (commands, problems) =
            parse_applies(serde_json::json!(["cogo_point", ""]));
        assert!(commands.is_empty());
        assert!(problems[0].contains("not a usable kind id"), "{problems:?}");
        let (commands, problems) =
            parse_applies(serde_json::json!(["cogo_point", 7]));
        assert!(commands.is_empty());
        assert!(problems[0].contains("not a usable kind id"), "{problems:?}");
        let (commands, problems) =
            parse_applies(serde_json::json!(["cogo_point", "a\u{7}b"]));
        assert!(commands.is_empty());
        assert!(problems[0].contains("may not carry"), "{problems:?}");
        let long = "ä".repeat(MAX_OP_ID_LEN + 1);
        let (commands, problems) =
            parse_applies(serde_json::json!(["cogo_point", long]));
        assert!(commands.is_empty());
        assert!(
            problems[0].contains(&MAX_OP_ID_LEN.to_string()),
            "{problems:?}"
        );
        let (commands, problems) = parse_applies(serde_json::json!("cogo_point"));
        assert!(commands.is_empty());
        assert!(problems[0].contains("is a list"), "{problems:?}");
        // Multi-byte kind ids are counted in characters, never sliced by
        // bytes: a length at the cap is accepted whole.
        let at_cap = "ä".repeat(MAX_OP_ID_LEN);
        let (commands, problems) = parse_applies(serde_json::json!([at_cap]));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(commands[0].applies_to, vec!["ä".repeat(MAX_OP_ID_LEN)]);
    }

    /// The ribbon binding is read: tab, group and the optional size, within
    /// the capability gate. A binding that fails any rule is dropped with a
    /// reason and its command stays.
    #[test]
    fn ribbon_binding_is_read_and_gated_on_the_capability() {
        let declarations = binding_declarations(hostop_with(serde_json::json!({
            "ribbon": { "tab": "Civil", "group": "Design", "size": "large" }
        })));
        let (commands, problems) = parse(&declarations);
        assert!(problems.is_empty(), "{problems:?}");
        let binding = commands[0].ribbon.as_ref().expect("the binding stands");
        assert_eq!((binding.tab.as_str(), binding.group.as_str()), ("Civil", "Design"));
        assert_eq!(binding.size, DeclaredButtonSize::Large);
        assert_eq!(declared_command_json(&commands[0])["ribbon"]["size"], "large");

        // The size default is small.
        let (commands, problems) = parse(&binding_declarations(hostop_with(
            serde_json::json!({ "ribbon": { "tab": "T", "group": "G" } }),
        )));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(commands[0].ribbon.as_ref().expect("binding").size, DeclaredButtonSize::Small);

        // Without the capability the binding is dropped with the reason and
        // the command stays.
        let declarations = serde_json::json!({
            "capabilities": ["entity.write.cogo_point@1"],
            "commands": [hostop_with(serde_json::json!({
                "ribbon": { "tab": "Civil", "group": "Design" }
            }))]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 1, "the command stays");
        assert!(commands[0].ribbon.is_none());
        assert!(problems[0].contains(CAP_UI_RIBBON), "{problems:?}");
        assert!(problems[0].contains("without the placement"), "{problems:?}");

        // A broken capabilities key gates the binding off too (fail-closed,
        // the write gate's rule).
        let declarations = serde_json::json!({
            "capabilities": "all",
            "commands": [hostop_with(serde_json::json!({
                "ribbon": { "tab": "Civil", "group": "Design" }
            }))]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 1);
        assert!(commands[0].ribbon.is_none());
        assert!(problems[0].contains(CAP_UI_RIBBON), "{problems:?}");
    }

    /// The ribbon binding's own rules: one commands tab per plugin, bounded
    /// visible-word titles, known size names, unknown keys refused — each
    /// drop keeps the command.
    #[test]
    fn ribbon_binding_rules_are_refused_with_reasons() {
        let with_ribbon = |ribbon: serde_json::Value| {
            parse(&binding_declarations(hostop_with(
                serde_json::json!({ "ribbon": ribbon }),
            )))
        };
        let (commands, problems) = with_ribbon(serde_json::json!({ "group": "G" }));
        assert!(commands[0].ribbon.is_none());
        assert!(problems[0].contains("tab"), "{problems:?}");
        let (commands, problems) = with_ribbon(serde_json::json!({ "tab": "T" }));
        assert!(commands[0].ribbon.is_none());
        assert!(problems[0].contains("group"), "{problems:?}");
        let (commands, problems) =
            with_ribbon(serde_json::json!({ "tab": "T", "group": "G", "size": "huge" }));
        assert!(commands[0].ribbon.is_none());
        assert!(problems[0].contains("size"), "{problems:?}");
        let (commands, problems) =
            with_ribbon(serde_json::json!({ "tab": "T", "group": "G", "icon": "x" }));
        assert!(commands[0].ribbon.is_none());
        assert!(problems[0].contains("icon"), "{problems:?}");
        let (commands, problems) =
            with_ribbon(serde_json::json!({ "tab": "T\u{a}X", "group": "G" }));
        assert!(commands[0].ribbon.is_none());
        assert!(problems[0].contains("may not carry"), "{problems:?}");
        let long = "t".repeat(MAX_OP_TEXT_LEN + 1);
        let (commands, problems) =
            with_ribbon(serde_json::json!({ "tab": long, "group": "G" }));
        assert!(commands[0].ribbon.is_none());
        assert!(
            problems[0].contains(&MAX_OP_TEXT_LEN.to_string()),
            "{problems:?}"
        );
        let (commands, problems) = with_ribbon(serde_json::json!("Civil"));
        assert!(commands[0].ribbon.is_none());
        assert!(problems[0].contains("is an object"), "{problems:?}");

        // One commands tab per plugin: the first binding names it, a second
        // command naming another tab loses its binding with the reason.
        let declarations = serde_json::json!({
            "capabilities": [CAP_UI_RIBBON],
            "commands": [
                hostop_with(serde_json::json!({
                    "ribbon": { "tab": "Civil", "group": "Design" }
                })),
                {
                    "id": "cvifc.second", "title": "Second", "kind": "Command",
                    "undo_label": "Second",
                    "ribbon": { "tab": "Other", "group": "Design" }
                }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 2);
        assert!(commands[0].ribbon.is_some());
        assert!(commands[1].ribbon.is_none());
        assert!(problems[0].contains("one commands tab"), "{problems:?}");
        // The same tab accepts the second binding.
        let declarations = serde_json::json!({
            "capabilities": [CAP_UI_RIBBON],
            "commands": [
                hostop_with(serde_json::json!({
                    "ribbon": { "tab": "Civil", "group": "Design" }
                })),
                {
                    "id": "cvifc.second", "title": "Second", "kind": "Command",
                    "undo_label": "Second",
                    "ribbon": { "tab": "Civil", "group": "Review" }
                }
            ]
        });
        let (commands, problems) = parse(&declarations);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(commands[1].ribbon.as_ref().expect("binding").group, "Review");

        // Multi-byte tab and group titles are kept exactly.
        let (commands, problems) = with_ribbon(serde_json::json!({
            "tab": "Bürgerbauten", "group": "Prüfung"
        }));
        assert!(problems.is_empty(), "{problems:?}");
        let binding = commands[0].ribbon.as_ref().expect("binding");
        assert_eq!((binding.tab.as_str(), binding.group.as_str()), ("Bürgerbauten", "Prüfung"));
    }

    /// The context-menu declaration is read: `"quad": true` within the
    /// capability gate; the key takes no value but true or false; a
    /// declaration without the key parses unchanged.
    #[test]
    fn quad_binding_is_read_and_gated_on_the_capability() {
        let (commands, problems) = parse(&binding_declarations(hostop_with(
            serde_json::json!({ "quad": true }),
        )));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(commands[0].quad);
        assert_eq!(declared_command_json(&commands[0])["quad"], true);

        let (commands, problems) = parse(&binding_declarations(hostop_with(
            serde_json::json!({ "quad": false }),
        )));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(!commands[0].quad);

        // Without the capability the entry is not accepted; the command stays.
        let declarations = serde_json::json!({
            "capabilities": [CAP_UI_RIBBON],
            "commands": [hostop_with(serde_json::json!({ "quad": true }))]
        });
        let (commands, problems) = parse(&declarations);
        assert_eq!(commands.len(), 1);
        assert!(!commands[0].quad);
        assert!(problems[0].contains(CAP_UI_QUAD), "{problems:?}");

        // The key takes no object and no text: every such value drops the
        // entry with the reason.
        for value in [serde_json::json!({}), serde_json::json!({"when": {}}), serde_json::json!("yes")] {
            let (commands, problems) = parse(&binding_declarations(
                hostop_with(serde_json::json!({ "quad": value })),
            ));
            assert_eq!(commands.len(), 1);
            assert!(!commands[0].quad);
            assert!(!problems.is_empty(), "{problems:?}");
        }

        // An older declaration without the key at all is unchanged.
        let (commands, problems) = parse(&binding_declarations(hostop_with(serde_json::json!({}))));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(!commands[0].quad);
        assert!(commands[0].ribbon.is_none());
        assert!(commands[0].applies_to.is_empty());
    }

    /// An argument schema that is an object but not a valid JSON Schema —
    /// `{"type": 7}` — drops the command at load with a problem naming the
    /// keyword, and a nested keyword is checked too; a boolean nested
    /// schema is valid and stands.
    #[test]
    fn declared_commands_drop_a_schema_that_is_not_valid_json_schema() {
        let command = |schema: serde_json::Value| {
            parse(&serde_json::json!({
                "commands": [ { "id": "cvifc.host", "title": "Host",
                    "kind": "HostOp", "op": "entity.create@1",
                    "input_schema": schema, "undo_label": "Host" } ]
            }))
        };
        let (commands, problems) = command(serde_json::json!({ "type": 7 }));
        assert!(commands.is_empty());
        assert!(problems[0].contains("not a valid"), "{problems:?}");
        assert!(problems[0].contains("\"type\""), "{problems:?}");
        let (commands, problems) = command(serde_json::json!({
            "type": "object", "properties": { "a": { "required": "x" } }
        }));
        assert!(commands.is_empty());
        assert!(problems[0].contains("\"required\""), "{problems:?}");
        let (commands, problems) = command(serde_json::json!({
            "type": "object", "properties": { "a": false }, "required": ["a"]
        }));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(commands.len(), 1);
    }

    /// A plugin declaring more than [`MAX_COMMANDS`] commands keeps the
    /// first 256; the excess is dropped with one problem line.
    #[test]
    fn declared_commands_keep_at_most_max_commands() {
        let entries: Vec<serde_json::Value> = (0..=MAX_COMMANDS)
            .map(|index| {
                serde_json::json!({ "id": format!("cvifc.command{index}"),
                    "title": "Command", "kind": "Command",
                    "undo_label": "Command" })
            })
            .collect();
        let (commands, problems) =
            parse(&serde_json::json!({ "commands": entries }));
        assert_eq!(commands.len(), MAX_COMMANDS);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("256"), "{problems:?}");
        assert_eq!(commands[MAX_COMMANDS - 1].id, "cvifc.command255");
    }

    /// The read `ops.commands@1` answers every item with the parsed list —
    /// and a plugin without commands with an empty list. Undo settings are
    /// refused per item, as for every read.
    #[test]
    fn the_commands_read_answers_a_plugin_with_and_without_commands() {
        let request = || OpRequest::new(21, OP_COMMANDS, 4, "{}".to_owned());
        let commands = vec![DeclaredCommand {
            id: "cvifc.make_point".to_owned(),
            title: "Make point".to_owned(),
            kind: DeclaredCommandKind::HostOp,
            op: Some(OP_CREATE.to_owned()),
            input_schema: Some(serde_json::json!({ "type": "object" })),
            undo_label: "Plugin point".to_owned(),
            applies_to: Vec::new(),
            ribbon: None,
            quad: false,
            recipe: None,
        }];
        let response = commands_response("test.commands.plugin", &commands, &request()).unwrap();
        assert_eq!(response.request_id, 21);
        assert_eq!(response.results.len(), 1);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the read applies its item");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        assert_eq!(summary["plugin"], "test.commands.plugin");
        assert_eq!(summary["commands"][0]["id"], "cvifc.make_point");
        assert_eq!(summary["commands"][0]["kind"], "HostOp");
        assert_eq!(summary["commands"][0]["op"], OP_CREATE);
        assert_eq!(response.undo_step, None);

        let response = commands_response("test.commands.plain", &[], &request()).unwrap();
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("a plugin without commands is answered too");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        assert_eq!(summary["plugin"], "test.commands.plain");
        assert_eq!(summary["commands"].as_array().map(Vec::len), Some(0));

        let mut with_undo = request();
        with_undo.undo = Some(OpUndo {
            label: "catalog".to_owned(),
            mode: OpUndoMode::Auto,
        });
        let response = commands_response("p", &commands, &with_undo).unwrap();
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"
        ));
    }

    /// The read `ops.commands@1` takes no arguments: an item with any
    /// argument key is refused per item with one field error naming it,
    /// and an item whose arguments are not a JSON object is refused too.
    #[test]
    fn the_commands_read_refuses_an_item_with_unknown_keys() {
        let commands = Vec::new();
        let request = OpRequest {
            request_id: 22,
            op_id: OP_COMMANDS.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![
                OpItem { item_id: 1, args_json: "{}".to_owned() },
                OpItem {
                    item_id: 2,
                    args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
                },
                OpItem {
                    item_id: 3,
                    args_json: r#"{"a":1,"b":2}"#.to_owned(),
                },
                OpItem { item_id: 4, args_json: "[1]".to_owned() },
            ],
        };
        let response = commands_response("p", &commands, &request).unwrap();
        assert_eq!(response.results.len(), 4);
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        let OpItemOutcome::Rejected { code, field_errors, .. } = &response.results[1].outcome
        else {
            panic!("an item with an unknown key is refused");
        };
        assert_eq!(code, "InvalidRequest");
        assert_eq!(field_errors.len(), 1);
        assert_eq!(field_errors[0].path, "/kind");
        assert_eq!(field_errors[0].code, "UnknownKey");
        let OpItemOutcome::Rejected { field_errors, .. } = &response.results[2].outcome
        else {
            panic!("an item with unknown keys is refused");
        };
        let paths: Vec<&str> = field_errors.iter().map(|error| error.path.as_str()).collect();
        assert_eq!(paths, vec!["/a", "/b"]);
        assert!(matches!(
            &response.results[3].outcome,
            OpItemOutcome::Rejected { message, .. }
                if message == "the item's arguments are not a JSON object"
        ));
    }

    /// S09 part 3: the provisional preview ops sit at the registry tail
    /// with the Stage effect, and the registry rules refuse undo settings
    /// and best-effort requests for them before anything runs.
    #[test]
    fn stage_ops_sit_at_the_registry_tail_as_stage() {
        let listed = find_op(OP_STAGE).expect("the stage op is listed");
        assert_eq!(listed.effect, OpEffect::Stage);
        assert!(!listed.best_effort);
        assert_eq!(listed.max_rows_examined, None);
        let listed = find_op(OP_STAGE_DISCARD).expect("the discard op is listed");
        assert_eq!(listed.effect, OpEffect::Stage);
        // The registry tail: the display-state ops, then the drawing ops.
        let tail: Vec<&str> = builtin_ops().iter().rev().skip(7).take(4).map(|op| op.op_id).collect();
        assert_eq!(tail, [OP_GRAPHICS_CLEAR, OP_GRAPHICS_SET, OP_STAGE_DISCARD, OP_STAGE]);
        // The catalog read lists them with their effect.
        let catalog = catalog_json();
        assert!(catalog.contains("\"op_id\":\"entity.stage@1\""));
        assert!(catalog.contains("\"op_id\":\"entity.stage_discard@1\""));

        // Undo settings are refused for both, before anything runs.
        for op_id in [OP_STAGE, OP_STAGE_DISCARD, OP_GRAPHICS_SET, OP_GRAPHICS_CLEAR] {
            let mut request = OpRequest::new(9, op_id, 1, "{}".to_owned());
            request.undo = Some(OpUndo {
                label: "preview".to_owned(),
                mode: OpUndoMode::Auto,
            });
            let refusal = check_registry_rules(&request)
                .unwrap()
                .expect("a per-item refusal");
            assert!(
                matches!(&refusal.results[0].outcome,
                    OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"),
                "{op_id} refuses undo settings"
            );
            assert_eq!(refusal.undo_step, None);
        }
        // A best-effort request is refused for a stage op.
        let mut request = OpRequest::new(10, OP_STAGE, 1, "{}".to_owned());
        request.apply = OpApply::BestEffort;
        let refusal = check_registry_rules(&request)
            .unwrap()
            .expect("a per-item refusal");
        assert!(matches!(
            &refusal.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "BestEffortNotAllowed"
        ));
    }

    /// S09 part 3: a stage item whose wire list is over the overlay caps is
    /// refused by the frame caps before the host looks at it — the item
    /// JSON cap bounds a wire list far below the overlay byte cap, so the
    /// cap check is the decoder's, and the host's overlay caps are the
    /// parsed wire count and the plugin's overlay count.
    #[test]
    fn stage_item_refuses_a_wire_list_over_the_wire_cap() {
        let descriptor = find_op(OP_STAGE).unwrap();
        let mut item_json = String::from(r#"{"key":"k","wires":["#);
        // One polyline per ~64 bytes; the item JSON cap is 64 KiB, so this
        // list crosses it before it crosses the overlay cap.
        item_json.push_str(
            &r#"{"Polyline":{"points":[[1.0,2.0,0.0],[3.0,4.0,0.0]],"color":null}},"#
                .repeat(1200),
        );
        item_json.push_str("[]]}");
        let request = OpRequest::new(11, OP_STAGE, 1, item_json);
        let error = descriptor.check_request(&request).unwrap_err();
        assert!(matches!(error, OpFrameError::JsonTooLarge { .. }));
    }
}

#[cfg(test)]
mod read_grant_tests {
    use super::*;

    fn refused(code: &str) -> OpResponse {
        OpResponse {
            request_id: 9,
            results: vec![OpItemResult {
                item_id: 1,
                outcome: OpItemOutcome::Rejected {
                    code: code.to_owned(),
                    message: "why".to_owned(),
                    field_errors: vec![OpFieldError {
                        path: "/a".to_owned(),
                        code: "X".to_owned(),
                        message: "field".to_owned(),
                    }],
                },
            }],
            undo_step: None,
        }
    }

    fn granted() -> OpResponse {
        OpResponse {
            request_id: 2,
            results: vec![OpItemResult {
                item_id: 1,
                outcome: OpItemOutcome::Applied {
                    summary_json: serde_json::json!({
                        "grant_id": "G7", "row_cap": 10, "byte_cap": 20, "expires_at_ms": 30
                    })
                    .to_string(),
                },
            }],
            undo_step: None,
        }
    }

    /// The grant is named on every item of the read, beside the item's own
    /// arguments, which stay.
    #[test]
    fn a_grant_names_every_item_of_a_read() {
        let grant = ReadGrant {
            grant_id: "G7".to_owned(),
            row_cap: 0,
            byte_cap: 0,
            expires_at_ms: 0,
        };
        let mut request = OpRequest::new(5, OP_GET, 1, r#"{"handle":"2A","paths":["/a"]}"#.to_owned());
        request.items.push(OpItem { item_id: 2, args_json: r#"{"handle":"2B"}"#.to_owned() });
        grant.stamp(&mut request);
        let item: serde_json::Value = serde_json::from_str(&request.items[0].args_json).unwrap();
        assert_eq!(item, serde_json::json!({"handle": "2A", "paths": ["/a"], "grant_id": "G7"}));
        let item: serde_json::Value = serde_json::from_str(&request.items[1].args_json).unwrap();
        assert_eq!(item, serde_json::json!({"handle": "2B", "grant_id": "G7"}));
    }

    /// The answer of an acquire is the grant; an answer that names none, or
    /// refuses, is a refusal.
    #[test]
    fn a_grant_is_read_from_the_answer_of_its_request() {
        let request = ReadGrant::request(3, 200_000, 8_388_608, 3_600_000).unwrap();
        assert_eq!(request.op_id, OP_READ_GRANT);
        let grant = ReadGrant::from_answer(&granted()).unwrap();
        assert_eq!(
            grant,
            ReadGrant { grant_id: "G7".to_owned(), row_cap: 10, byte_cap: 20, expires_at_ms: 30 }
        );
        assert_eq!(
            ReadGrant::from_answer(&refused("ReadBudgetExhausted")).unwrap_err().code,
            "ReadBudgetExhausted"
        );
        let empty = OpResponse { request_id: 0, results: Vec::new(), undo_step: None };
        assert_eq!(ReadGrant::from_answer(&empty).unwrap_err().code, "BadAnswer");
    }

    /// Only the host's refusals of a grant mean the grant is lost; any other
    /// refusal is an answer to the read.
    #[test]
    fn only_a_refused_grant_is_a_refused_grant() {
        for code in ["NoReadGrant", "UnknownGrant", "GrantExpired"] {
            assert!(ReadGrant::refused(&refused(code)), "{code}");
        }
        assert!(!ReadGrant::refused(&refused("ReadBudgetExhausted")));
        assert!(!ReadGrant::refused(&granted()));
    }

    /// A read runs under a grant it acquired; one whose grant the host
    /// refuses runs again under a grant acquired afresh, and the plugin holds
    /// that one.
    #[test]
    fn a_read_acquires_a_grant_and_renews_a_refused_one() {
        let read = OpRequest::new(11, OP_GET, 1, r#"{"handle":"2A"}"#.to_owned());
        let mut seen: Vec<(String, String)> = Vec::new();
        let mut grant = None;
        let mut reads = 0;
        let answer = read_with_grant(
            |request: &OpRequest| {
                seen.push((request.op_id.clone(), {
                    serde_json::from_str::<serde_json::Value>(&request.items[0].args_json)
                        .unwrap()["grant_id"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned()
                }));
                Ok(if request.op_id == OP_READ_GRANT {
                    granted()
                } else {
                    reads += 1;
                    // The first read names a grant the host no longer holds;
                    // the second one is answered.
                    let mut answer = granted();
                    if reads == 1 {
                        answer.results[0].outcome = OpItemOutcome::Rejected {
                            code: "GrantExpired".to_owned(),
                            message: String::new(),
                            field_errors: Vec::new(),
                        };
                    }
                    answer
                })
            },
            &mut grant,
            &read,
        )
        .unwrap();
        assert!(matches!(answer.results[0].outcome, OpItemOutcome::Applied { .. }));
        let grant_op = OP_READ_GRANT.to_owned();
        assert_eq!(
            seen,
            vec![
                (grant_op.clone(), String::new()),
                (OP_GET.to_owned(), "G7".to_owned()),
                (grant_op, String::new()),
                (OP_GET.to_owned(), "G7".to_owned()),
            ],
            "the refused grant is replaced once"
        );
        assert_eq!(grant.map(|grant| grant.grant_id), Some("G7".to_owned()));
    }

    /// A host that did not run the frame is the reason; no grant is held.
    #[test]
    fn a_read_whose_frame_did_not_run_says_why() {
        let request = OpRequest::new(12, OP_GET, 1, "{}".to_owned());
        let mut grant = None;
        let reason = read_with_grant(|_| Err("busy".to_owned()), &mut grant, &request).unwrap_err();
        assert_eq!(reason, "busy");
        assert!(grant.is_none());
    }

    /// A refusal is read from one item or from the first refused item of an
    /// answer, with the host's field reasons on its line.
    #[test]
    fn a_refusal_is_read_from_an_answer() {
        let answer = refused("NumberInUse");
        let refusal = answer.first_refusal().expect("one refusal");
        assert_eq!(refusal.code, "NumberInUse");
        assert_eq!(refusal.field_errors[0].path, "/a");
        assert_eq!(refusal.text(), "NumberInUse: why [/a: field]");
        assert!(answer.results[0].outcome.refusal().is_some());
        assert!(granted().first_refusal().is_none());
        assert_eq!(OpRefusal::new("BadAnswer", "no JSON").text(), "BadAnswer: no JSON");
    }
}
