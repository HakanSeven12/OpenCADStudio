//! The change and delete ops (API v47, stage S05b): `entity.update@1` and
//! `entity.delete@1`.
//!
//! A plugin changes or removes civil objects through the host's own change
//! and removal functions — the same functions the host's civil commands
//! run. One request item names one object (`ref`, hexadecimal handle text),
//! the drawing revision it expects (`expected_rev`, required), and — for
//! the change op — a list of `set` writes whose every path is a `/civil`
//! field of the kind's catalog ([`crate::plugin::kinds`]) marked writable,
//! with the value in the form `entity.get@1` returns it (a `null` clears an
//! optional text). The boundaries the ops keep, the same as
//! `entity.create@1` ([`crate::plugin::writes`]):
//!
//! - **Rights before work.** The caller's declarations must list the same
//!   capability the create op takes, `entity.write.<kind>@1`, checked
//!   against the authenticated calling plugin. The gate is fail-closed.
//! - **Registry rules first.** Both ops are `Mutate` registry entries: the
//!   shared caps are checked before anything runs, a best-effort request is
//!   refused, and undo settings are the ops' to judge.
//! - **Applied as a whole — or best-effort where asked.** Every item is
//!   validated first. The request is all-or-nothing per request unless it
//!   asks `apply: "best_effort"` (the ops over existing objects declare it,
//!   for imports and bulk edits): then items that pass validation are
//!   applied and items that fail are refused, each with its own reason, in
//!   one undo step for the applied items. The items are judged in request
//!   order against an overlay the applied items build —
//!   the points they renumber or remove, the group records they set or a
//!   cascade rewrites, each member list resolved to the numbers the
//!   earlier items leave alive — so a later item is checked against the
//!   drawing as its earlier applied siblings leave it: a member list may
//!   name no number they take away, and no rewrite may empty a group. Two
//!   items that touch the same object or claim the same name or number are
//!   refused at validation with a per-item reason — with the comparisons
//!   the host's own writers use (a point or group name in any case), and a
//!   number another item holds or claims refused alike — so a validated
//!   item cannot fail while it is applied on its own input, and what
//!   was validated is what the apply writes. The drawing's point
//!   support is a precondition read before the writes are: a drawing the
//!   host's point and point-group setters would refuse while applying (no
//!   readable point settings, one point root without the other, no
//!   automatic group in the point-group node) refuses every point and
//!   group item at validation. A renumber is judged the same
//!   way: the host's point writes re-resolve the groups' member lists, so
//!   a renumber that would leave a group without members is refused. A
//!   request whose items are all refused (all-or-nothing), or none of
//!   whose items applies (best-effort, where the op allows it), changes
//!   nothing, opens no step and reports none; a request whose writes the
//!   host re-resolves to the values the objects already carry lands no step
//!   of its own either. When a write fails anyway, the items that applied
//!   keep their changes and every later item is answered with that reason —
//!   the best-effort contract, and the only choice for a request that
//!   joined an open group, which cannot roll back without undoing the whole
//!   gesture; a request that owns its undo group is rolled back first, so
//!   nothing of it is left. There is no rollback inside a gesture: the
//!   items a joined or best-effort request applied before a failure stay
//!   inside the gesture and the rest is refused. The writes of one item
//!   are applied together.
//! - **One undo step.** `undo: { label, mode }` is required with a label
//!   that is not empty. With `mode: Auto` and no undo group open, a request
//!   that changes anything opens exactly one step named by the label. With
//!   `mode: JoinExisting`, or with `Auto` while the plugin's undo group is
//!   open, the request joins that group instead: it opens no step, its
//!   changes land in the group's single step — which the plugin closes
//!   with `end_undo_group`, and teardown closes when the plugin's command
//!   ends, is cancelled, hits its deadline, or its process goes away — and
//!   the answer's `undo_step` names that step when the group lands one (the
//!   history's own comparison decides, so a write the host re-resolves to
//!   the stored values names the step only when the gesture still lands
//!   one). The host holds one open undo group per drawing tab and binds it
//!   to the plugin that opened it. `JoinExisting` without an open group,
//!   or with a group another plugin owns, is refused with `NoOpenGroup`.
//!   The op is served on the active tab. (A gradient operation for
//!   alignments does not exist: the host has no function that changes an
//!   existing profile's grade points.)
//! - **The delete's group check.** Before a point is removed, the named
//!   point groups whose member list carries its number refuse the item
//!   (the first groups named, the true count stated) unless the item asked
//!   `cascade: true`; with the cascade the point is removed from those
//!   groups with the host's point-group setter in the same undo step. A
//!   group the setter cannot rewrite — one the cascade would leave empty —
//!   refuses the item at validation. The scan runs under the shared scan
//!   cap the op's registry entry declares ([`ocs_plugin_api::ops::
//!   MAX_ROWS_EXAMINED`]). The automatic group `_All Points` never appears
//!   in the check: the removal function rewrites its record itself
//!   ([`crate::plugin::dependents::groups_listing_point`]).
//! - **Per-item scans.** The checks decode what they read once per item:
//!   the point database, the point group records.

use document::entities::ExtendedEntityData;
use document::{EntityType, Handle};
use ocs_plugin_api::ops::{
    self, OpFieldError, OpItemOutcome, OpItemResult, OpRequest, OpResponse, OpUndoStep,
    MAX_OP_FIELD_ERRORS, MAX_SUMMARY_ENTRIES, MAX_UPDATE_WRITES,
};
use serde_json::Value;

use super::kinds::CivilKind;
use super::ops::OpContext;
use super::writes::{
    arguments_not_an_object, arguments_refusal, is_host_assigned_path, next_step_id,
    point_support_refusal, position_value, record_fields, undo_plan, UndoPlan, write_allowed,
};

// ------------------------------------------------------------- the ops

/// Serves a well-formed `entity.update@1` request: the registry rules
/// first, then the request's undo rules and write cap, then the items —
/// all validated, and only a request whose every item passes is applied,
/// inside one undo step. `Err` refuses the request as a whole.
pub(crate) fn entity_update(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    mutate(context, request, Op::Update)
}

/// Serves a well-formed `entity.delete@1` request the same way. An item is
/// served for a COGO point; before the removal, the named point groups
/// whose member list carries the point's number refuse the item unless it
/// asked `cascade: true`, and with the cascade the point is removed from
/// those groups with the host's point-group setter in the same undo step.
pub(crate) fn entity_delete(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    mutate(context, request, Op::Delete)
}

/// Which write op a request drives: both share the driver below.
#[derive(Clone, Copy, PartialEq)]
enum Op {
    Update,
    Delete,
}

impl Op {
    /// The code an apply-phase failure is answered with.
    fn failure_code(self) -> &'static str {
        match self {
            Op::Update => "UpdateFailed",
            Op::Delete => "DeleteFailed",
        }
    }
}

// ------------------------------------------------------ what an item does

/// What one validated item applies.
enum Task {
    /// A COGO point's change: the object, the point's current values
    /// (validated to be in the drawing's point database) and the writes.
    UpdatePoint(UpdatePoint),
    /// A point group's change: the object, the group's current record
    /// values and the writes.
    UpdateGroup(UpdateGroup),
    /// A COGO point's removal, with the named groups whose member list
    /// carries its number when the item asked for the cascade — each with
    /// the values its record keeps and its list without the point.
    DeletePoint(DeletePoint),
}

/// A COGO point's change.
struct UpdatePoint {
    handle: Handle,
    current: PointNow,
    set: PointSet,
}

/// A point's current values, as the point database carries them (a
/// position elevation of [`document::classes::civil::NO_ELEVATION`] is the
/// stored form of "no elevation"). The name is not kept: a name write goes
/// through the naming function beside the change function, which takes the
/// new name alone.
struct PointNow {
    number: u32,
    position: [f64; 3],
    description: Option<String>,
}

/// The writes of one point item: a field the item does not write stays
/// `None`; a written text is `Some(None)` for `null` (clearing) and
/// `Some(Some(text))` for text.
#[derive(Default)]
struct PointSet {
    number: Option<u32>,
    position: Option<[f64; 3]>,
    description: Option<Option<String>>,
    name: Option<Option<String>>,
}

/// A point group's change.
struct UpdateGroup {
    handle: Handle,
    current: GroupNow,
    set: GroupSet,
}

/// A point group's current values, as its record carries them — or as the
/// earlier items of one request leave them (the overlay below).
#[derive(Clone)]
struct GroupNow {
    name: String,
    description: String,
    numbers: Vec<u32>,
}

/// The writes of one group item (the text rule as for the point).
#[derive(Default)]
struct GroupSet {
    name: Option<String>,
    description: Option<Option<String>>,
    numbers: Option<Vec<u32>>,
}

/// A point's removal.
struct DeletePoint {
    handle: Handle,
    number: u32,
    cascade: Vec<CascadeGroup>,
}

/// One group the cascade rewrites: its current record values and its
/// member list without the point.
struct CascadeGroup {
    handle: Handle,
    name: String,
    description: String,
    numbers: Vec<u32>,
}

/// What one applied item answered with: the object, its kind, and — for a
/// removal — the point's number and the groups the cascade removed it
/// from.
struct Applied {
    handle: Handle,
    kind_id: &'static str,
    number: Option<u32>,
    groups: Vec<Handle>,
}

impl Task {
    /// The object the task touches.
    fn handle(&self) -> Handle {
        match self {
            Task::UpdatePoint(task) => task.handle,
            Task::UpdateGroup(task) => task.handle,
            Task::DeletePoint(task) => task.handle,
        }
    }

    /// What the task claims for the rules between the items: the new point
    /// number, point name and group name it would take — a claim only for
    /// a value that differs from the object's current one.
    fn claims(&self) -> (Option<u32>, Option<String>, Option<String>) {
        match self {
            Task::UpdatePoint(task) => (task.set.number, task.set.name.clone().flatten(), None),
            Task::UpdateGroup(task) => (None, None, task.set.name.clone()),
            Task::DeletePoint(_) => (None, None, None),
        }
    }

    /// What the task changes, through the host's own functions — the same
    /// functions the host's civil commands run — and the entity additions
    /// the tab's scene must hear about (a point is an entity; a point group
    /// is an object, which the scene carries only through the dirty flag
    /// and the view publish, as for the create op).
    fn apply(
        self,
        context: &mut OpContext<'_, '_>,
        changes: &mut Vec<(Handle, crate::scene::ChangeKind)>,
    ) -> Result<Applied, String> {
        use document::classes::civil as c3d;
        use document::types::Vector3;
        match self {
            Task::UpdatePoint(UpdatePoint {
                handle,
                current,
                set,
            }) => {
                // The change function sets number, position and description
                // together, so a field the item does not write keeps the
                // value validated above; the naming function is called
                // beside it when the item writes the name.
                if set.number.is_some() || set.position.is_some() || set.description.is_some() {
                    let number = set.number.unwrap_or(current.number);
                    let position = set.position.unwrap_or(current.position);
                    let description = set.description.unwrap_or(current.description.clone());
                    c3d::set_cogo_point(
                        context.session.document_mut(),
                        handle,
                        number,
                        Vector3::new(position[0], position[1], position[2]),
                        description.as_deref(),
                    )
                    .map_err(|e| e.to_string())?;
                    changes.push((handle, crate::scene::ChangeKind::Modified));
                }
                if let Some(name) = set.name {
                    c3d::set_cogo_point_name(
                        context.session.document_mut(),
                        handle,
                        name.as_deref(),
                    )
                    .map_err(|e| e.to_string())?;
                    changes.push((handle, crate::scene::ChangeKind::Modified));
                }
                Ok(Applied {
                    handle,
                    kind_id: "cogo_point",
                    number: None,
                    groups: Vec::new(),
                })
            }
            Task::UpdateGroup(UpdateGroup {
                handle,
                current,
                set,
            }) => {
                // The setter sets name, description and member list
                // together; a field the item does not write keeps the value
                // validated above. An item whose writes all resolved to
                // what the group already carries runs no write at all, like
                // the point's change above: nothing is applied for it, and
                // it lands no step.
                if set.name.is_none() && set.description.is_none() && set.numbers.is_none() {
                    return Ok(Applied {
                        handle,
                        kind_id: "point_group",
                        number: None,
                        groups: Vec::new(),
                    });
                }
                let name = set.name.unwrap_or(current.name);
                let description = match set.description {
                    Some(None) => String::new(),
                    Some(Some(text)) => text,
                    None => current.description,
                };
                let numbers = set.numbers.unwrap_or(current.numbers);
                c3d::set_point_group(
                    context.session.document_mut(),
                    handle,
                    &name,
                    Some(&description),
                    &numbers,
                )
                .map_err(|e| e.to_string())?;
                Ok(Applied {
                    handle,
                    kind_id: "point_group",
                    number: None,
                    groups: Vec::new(),
                })
            }
            Task::DeletePoint(DeletePoint {
                handle,
                number,
                cascade,
            }) => {
                // The cascade first: every listed group keeps its name and
                // description and holds its member list without the point.
                let mut groups = Vec::with_capacity(cascade.len());
                for group in &cascade {
                    c3d::set_point_group(
                        context.session.document_mut(),
                        group.handle,
                        &group.name,
                        Some(&group.description),
                        &group.numbers,
                    )
                    .map_err(|e| e.to_string())?;
                    groups.push(group.handle);
                }
                c3d::remove_cogo_point(context.session.document_mut(), handle)
                    .map_err(|e| e.to_string())?;
                changes.push((handle, crate::scene::ChangeKind::Removed));
                Ok(Applied {
                    handle,
                    kind_id: "cogo_point",
                    number: Some(number),
                    groups,
                })
            }
        }
    }
}

/// How many items from `start` on are point changes that only move or
/// rename a point, each point once (0 or 1 when there is no such run).
/// Renumbering and description changes keep the per-point path.
fn move_run(judged: &[(u32, Result<Task, OpItemOutcome>)], start: usize) -> usize {
    let mut seen = std::collections::HashSet::new();
    (start..judged.len())
        .take_while(|&at| match &judged[at].1 {
            Ok(Task::UpdatePoint(task)) => {
                task.set.number.is_none()
                    && task.set.description.is_none()
                    && seen.insert(task.handle)
            }
            _ => false,
        })
        .count()
}

/// Moves and renames a run of points as [`Task::apply`] does each, through
/// the host's one-pass functions: every move first, then every name. A
/// refusal of either leaves the database as the functions found it.
fn apply_moves(
    context: &mut OpContext<'_, '_>,
    tasks: Vec<UpdatePoint>,
    changes: &mut Vec<(Handle, crate::scene::ChangeKind)>,
) -> Result<Vec<Applied>, String> {
    use document::classes::civil as c3d;
    use document::types::Vector3;
    let positions: Vec<(Handle, Vector3)> = tasks
        .iter()
        .filter_map(|task| {
            task.set
                .position
                .map(|p| (task.handle, Vector3::new(p[0], p[1], p[2])))
        })
        .collect();
    let names: Vec<(Handle, Option<&str>)> = tasks
        .iter()
        .filter_map(|task| task.set.name.as_ref().map(|name| (task.handle, name.as_deref())))
        .collect();
    let document = context.session.document_mut();
    c3d::set_cogo_point_positions(document, &positions).map_err(|e| e.to_string())?;
    c3d::set_cogo_point_names(document, &names).map_err(|e| e.to_string())?;
    let mut applied = Vec::with_capacity(tasks.len());
    for task in &tasks {
        if task.set.position.is_some() || task.set.name.is_some() {
            changes.push((task.handle, crate::scene::ChangeKind::Modified));
        }
        applied.push(Applied {
            handle: task.handle,
            kind_id: "cogo_point",
            number: None,
            groups: Vec::new(),
        });
    }
    Ok(applied)
}

// ------------------------------------------------- the items' overlay

/// What the earlier items of one request do to the drawing, as the later
/// items' checks see it: the number a renumbered point carries, the points
/// an earlier item removes, and each group's record (name, description,
/// member numbers) as an earlier item set it or a cascade rewrote it. The
/// setter resolves a member list against the drawing's point database when
/// it writes it and silently drops the numbers no point carries, so the
/// overlay keeps each group's list resolved the same way — only the
/// numbers the earlier items leave alive. Every item is validated against
/// the stored drawing plus this overlay, and the values an item takes from
/// it are the values its write applies: a request whose items all pass
/// cannot damage itself while it is applied.
#[derive(Default)]
struct Overlay {
    /// Handle → the point's number after the earlier items that renumbered
    /// it. The host's point writes re-resolve every named group's member
    /// list against the database they leave, so a renumber takes the old
    /// number out of the groups that hold it — the overlay models that
    /// resolution on read, against the numbers the earlier items leave
    /// alive.
    point_number: Vec<(Handle, u32)>,
    /// The points an earlier item removes.
    removed: Vec<Handle>,
    /// Handle → the group's record values after the earlier items, already
    /// resolved to the numbers that stay alive.
    groups: Vec<(Handle, GroupNow)>,
}

impl Overlay {
    /// The group's record values after the earlier items: what an earlier
    /// item set or a cascade rewrote, or the stored record with its member
    /// list resolved to the numbers the earlier items leave alive. `None`
    /// for a handle that names no named point group record (the automatic
    /// group's marker or a record without a readable name).
    fn group_now(&self, document: &document::Document, handle: Handle) -> Option<GroupNow> {
        if let Some((_, taken)) = self.groups.iter().find(|(h, _)| *h == handle) {
            return Some(taken.clone());
        }
        let mut now = stored_group_now(document, handle)?;
        let alive = self.alive_numbers(document);
        now.numbers.retain(|number| alive.contains(number));
        Some(now)
    }

    /// The numbers the drawing's point database carries after the earlier
    /// items: the stored numbers, with the renumbered points' old numbers
    /// and the removed points' numbers gone and the new numbers in.
    fn alive_numbers(&self, document: &document::Document) -> std::collections::BTreeSet<u32> {
        let mut alive: std::collections::BTreeSet<u32> =
            crate::plugin::writes::stored_points(document)
                .iter()
                .map(|point| point.number)
                .collect();
        for (handle, _) in &self.point_number {
            if let Some(stored) = point_number_of(document, *handle) {
                alive.remove(&stored);
            }
        }
        for handle in &self.removed {
            if let Some(stored) = point_number_of(document, *handle) {
                alive.remove(&stored);
            }
        }
        for (_, number) in &self.point_number {
            alive.insert(*number);
        }
        alive
    }

    /// Folds one judged item's effect into the overlay, in request order —
    /// the writes it recorded are the writes its apply runs.
    fn record(&mut self, task: &Task) {
        match task {
            Task::UpdatePoint(task) => {
                if let Some(number) = task.set.number {
                    self.point_number.push((task.handle, number));
                }
            }
            Task::UpdateGroup(task) => {
                let name = task
                    .set
                    .name
                    .clone()
                    .unwrap_or_else(|| task.current.name.clone());
                let description = match &task.set.description {
                    Some(None) => String::new(),
                    Some(Some(text)) => text.clone(),
                    None => task.current.description.clone(),
                };
                let numbers = task
                    .set
                    .numbers
                    .clone()
                    .unwrap_or_else(|| task.current.numbers.clone());
                self.groups.push((
                    task.handle,
                    GroupNow {
                        name,
                        description,
                        numbers,
                    },
                ));
            }
            Task::DeletePoint(task) => {
                self.removed.push(task.handle);
                for group in &task.cascade {
                    self.groups.push((
                        group.handle,
                        GroupNow {
                            name: group.name.clone(),
                            description: group.description.clone(),
                            numbers: group.numbers.clone(),
                        },
                    ));
                }
            }
        }
    }
}

/// The record values the point group `handle` keeps in the drawing: its
/// name, description and member numbers, the way the reads serve them.
/// `None` for a handle that names no `AECC_POINT_PG` record, the automatic
/// group, or a record that carries no name the host's setter can keep.
fn stored_group_now(document: &document::Document, handle: Handle) -> Option<GroupNow> {
    let object = group_record(document, handle)?;
    let decoded = object.decode();
    if decoded.strings.iter().any(|s| s == "AeccImpAllPointsPG") {
        return None;
    }
    let name = decoded
        .strings
        .first()
        .filter(|name| !name.is_empty())
        .cloned()?;
    Some(GroupNow {
        name,
        description: decoded.strings.get(1).cloned().unwrap_or_default(),
        numbers: object.point_group_numbers(),
    })
}

/// The summary of one applied item: the changed or removed object, its
/// kind and the drawing's revision; the delete op adds the point's number
/// and the groups the cascade removed it from (the first
/// [`MAX_SUMMARY_ENTRIES`] handles, with the true count and a truncation
/// flag beside them).
fn summary(op: Op, applied: &Applied, revision: u64) -> String {
    let mut object = serde_json::Map::new();
    object.insert(
        "ref".to_owned(),
        serde_json::json!(format!("{:X}", applied.handle.value())),
    );
    object.insert("kind".to_owned(), serde_json::json!(applied.kind_id));
    object.insert("rev".to_owned(), serde_json::json!(revision));
    if op == Op::Delete {
        object.insert(
            "number".to_owned(),
            applied
                .number
                .map(|n| serde_json::json!(n))
                .unwrap_or(Value::Null),
        );
        let truncated = applied.groups.len() > MAX_SUMMARY_ENTRIES;
        object.insert("groups".to_owned(), serde_json::json!(applied.groups.len()));
        object.insert(
            "removed_from_groups".to_owned(),
            serde_json::Value::Array(
                applied
                    .groups
                    .iter()
                    .take(MAX_SUMMARY_ENTRIES)
                    .map(|handle| serde_json::json!(format!("{:X}", handle.value())))
                    .collect(),
            ),
        );
        object.insert("groups_truncated".to_owned(), serde_json::json!(truncated));
    }
    Value::Object(object).to_string()
}

// ------------------------------------------------------ the item judges

/// The verdict on one item: validated arguments, or a per-item refusal.
/// Reads the drawing (pure — nothing runs here) for the checks the change
/// and removal functions would make while applying, so an item that passes
/// validation cannot fail the request's apply for its own input's sake.
fn judge_item(
    op: Op,
    plugin_id: &str,
    document: &document::Document,
    revision: u64,
    args_json: &str,
    overlay: &Overlay,
) -> Result<Task, OpItemOutcome> {
    let parsed: Value = serde_json::from_str(args_json).map_err(arguments_refusal)?;
    let Some(map) = parsed.as_object() else {
        return Err(arguments_not_an_object());
    };
    match op {
        Op::Update => judge_update(plugin_id, document, revision, map, overlay),
        Op::Delete => judge_delete(plugin_id, document, revision, map, overlay),
    }
}

/// The verdict on one `entity.update@1` item.
fn judge_update(
    plugin_id: &str,
    document: &document::Document,
    revision: u64,
    map: &serde_json::Map<String, Value>,
    overlay: &Overlay,
) -> Result<Task, OpItemOutcome> {
    let unknown = unknown_key_errors(map, &["ref", "expected_rev", "writes"]);
    if !unknown.is_empty() {
        return Err(refused(
            "InvalidRequest",
            "update takes no item keys but \"ref\", \"expected_rev\" and \"writes\"",
            unknown,
        ));
    }
    let handle = ref_of(map)?;
    let kind = kind_of(plugin_id, document, handle, "change")?;
    if !matches!(kind.id, "cogo_point" | "point_group") {
        return Err(refused(
            "NotServedByUpdate",
            &format!("no change is served for kind {:?} in this version", kind.id),
            Vec::new(),
        ));
    }
    expected_revision(map, revision)?;
    // The drawing's point support is read before the writes are: the
    // host's point and group setters refuse (or, for a half-written root,
    // rebuild and drop) a drawing whose support does not hold, so a
    // request that would fail or lose data while it is applied is refused
    // here instead, per item.
    if let Some((code, reason)) = point_support_refusal(document) {
        return Err(refused(code, &reason, Vec::new()));
    }
    let writes = writes_of(map)?;
    // The kind's catalog decides which paths the item may name.
    let record = record_fields(kind);
    let mut errors: Vec<OpFieldError> = Vec::new();
    let mut sets: Vec<(&'static str, &Value)> = Vec::new();
    for (index, write) in writes.iter().enumerate() {
        write_of(&record, kind, write, index, &mut errors, &mut sets);
    }
    let task = match kind.id {
        "cogo_point" => {
            let (current, set) = cogo_point_update(&mut errors, &sets, document, handle, overlay);
            Task::UpdatePoint(UpdatePoint {
                handle,
                current,
                set,
            })
        }
        "point_group" => {
            let (current, set) = point_group_update(&mut errors, &sets, document, handle, overlay);
            Task::UpdateGroup(UpdateGroup {
                handle,
                current,
                set,
            })
        }
        // The registry only reaches here for the two served kinds.
        _ => unreachable!("kind {} carries no change form", kind.id),
    };
    if errors.is_empty() {
        Ok(task)
    } else {
        Err(refused(
            "InvalidParams",
            "the item's writes do not fit the kind's catalog",
            errors.into_iter().take(MAX_OP_FIELD_ERRORS).collect(),
        ))
    }
}

/// The verdict on one `entity.delete@1` item.
fn judge_delete(
    plugin_id: &str,
    document: &document::Document,
    revision: u64,
    map: &serde_json::Map<String, Value>,
    overlay: &Overlay,
) -> Result<Task, OpItemOutcome> {
    let unknown = unknown_key_errors(map, &["ref", "expected_rev", "cascade"]);
    if !unknown.is_empty() {
        return Err(refused(
            "InvalidRequest",
            "delete takes no item keys but \"ref\", \"expected_rev\" and \"cascade\"",
            unknown,
        ));
    }
    let handle = ref_of(map)?;
    let kind = kind_of(plugin_id, document, handle, "delete")?;
    expected_revision(map, revision)?;
    // The drawing's point support, as the change op reads it: the removal
    // and its cascade run the host's point and point-group setters, which
    // refuse (or rebuild and drop) a drawing whose support does not hold.
    if let Some((code, reason)) = point_support_refusal(document) {
        return Err(refused(code, &reason, Vec::new()));
    }
    if kind.id != "cogo_point" {
        return Err(refused(
            "NotServedByDelete",
            &format!("no delete is served for kind {:?} in this version", kind.id),
            Vec::new(),
        ));
    }
    match map.get("cascade") {
        None | Some(Value::Bool(_)) => {}
        Some(_) => {
            return Err(refused(
                "InvalidRequest",
                "\"cascade\" is true or false",
                vec![field_error(
                    "/cascade",
                    "InvalidValue",
                    "cascade must be a boolean",
                )],
            ))
        }
    }
    let cascade = map.get("cascade").and_then(Value::as_bool).unwrap_or(false);
    let number = point_number_of(document, handle).ok_or_else(|| {
        refused(
            "UnknownPoint",
            "the ref names no point of the drawing's point database",
            Vec::new(),
        )
    })?;
    // The named groups whose member list carries the point decide: without
    // the cascade they refuse the item (the first groups named, the true
    // count stated); with it, the values the cascade rewrites are read
    // from the record as the earlier items leave it, and a group the
    // setter could not rewrite — or whose member list the earlier items
    // and the removal would empty — refuses the item here. The scan runs
    // under the shared cap the op's registry entry declares.
    let listed = match super::dependents::groups_listing_point(
        document,
        number,
        u64::from(ops::MAX_ROWS_EXAMINED),
    ) {
        Ok(listed) => listed,
        Err(_) => {
            return Err(refused(
                "ScanCapExceeded",
                &format!(
                    "finding the point groups that list point {number} would examine \
                     more than the {} rows one scan may examine",
                    ops::MAX_ROWS_EXAMINED
                ),
                Vec::new(),
            ))
        }
    };
    // A group an earlier item has already taken the point's number out of
    // does not list it any more; a record the overlay cannot read stays in
    // the list, and the cascade check below refuses it.
    let listed = listed
        .into_iter()
        .filter(|listing| {
            overlay
                .group_now(document, listing.handle)
                .is_none_or(|now| now.numbers.contains(&number))
        })
        .collect::<Vec<_>>();
    if !listed.is_empty() && !cascade {
        return Err(has_dependents(&listed, number));
    }
    let cascade = listed
        .into_iter()
        .map(|listing| group_for_cascade(document, overlay, listing, number))
        .collect::<Result<Vec<_>, OpItemOutcome>>()?;
    Ok(Task::DeletePoint(DeletePoint {
        handle,
        number,
        cascade,
    }))
}

/// One listed group as the cascade needs it: the values its record keeps
/// as the earlier items leave them, and its member list without the point.
/// A group the setter could not rewrite — one the overlay cannot read (no
/// name the setter can keep), or one the cascade would leave empty (the
/// setter refuses an empty member list) — refuses the item here. A number
/// no point carries after the earlier items is dropped, the way the
/// setter's own resolution drops it, so the write validated is the write
/// applied.
fn group_for_cascade(
    document: &document::Document,
    overlay: &Overlay,
    listing: super::dependents::PointGroupListing,
    number: u32,
) -> Result<CascadeGroup, OpItemOutcome> {
    let Some(now) = overlay.group_now(document, listing.handle) else {
        return Err(refused(
            "CascadeFailed",
            "a listing group's record cannot be read, so the cascade cannot \
             rewrite it",
            vec![field_error(
                "/cascade",
                "GroupUnwritable",
                &format!("the group at {:X}", listing.handle.value()),
            )],
        ));
    };
    let mut numbers = now.numbers;
    numbers.retain(|&n| n != number);
    if numbers.is_empty() {
        return Err(refused(
            "CascadeFailed",
            &format!(
                "the cascade would leave point group {:?} without members and the \
                 host's setter refuses an empty member list",
                now.name
            ),
            vec![field_error(
                "/cascade",
                "GroupWouldEmpty",
                &format!(
                    "point group {:?} ({:X}) holds only point {number}",
                    now.name,
                    listing.handle.value()
                ),
            )],
        ));
    }
    Ok(CascadeGroup {
        handle: listing.handle,
        name: now.name,
        description: now.description,
        numbers,
    })
}

/// The refusal for a point that named groups list: the first groups named,
/// the true count stated.
fn has_dependents(listed: &[super::dependents::PointGroupListing], number: u32) -> OpItemOutcome {
    let mut names = listed
        .iter()
        .take(MAX_SUMMARY_ENTRIES)
        .map(|group| format!("{:?}", group.name))
        .collect::<Vec<_>>()
        .join(", ");
    if listed.len() > MAX_SUMMARY_ENTRIES {
        names.push_str(", …");
    }
    let mut errors = listed
        .iter()
        .take(MAX_SUMMARY_ENTRIES)
        .map(|group| {
            field_error(
                "/cascade",
                "ListGroup",
                &format!(
                    "point group {:?} ({:X}) lists point {number}",
                    group.name,
                    group.handle.value()
                ),
            )
        })
        .collect::<Vec<_>>();
    if listed.len() > MAX_SUMMARY_ENTRIES {
        errors.push(field_error(
            "/cascade",
            "ListTruncated",
            &format!(
                "{} more groups list the point",
                listed.len() - MAX_SUMMARY_ENTRIES
            ),
        ));
    }
    refused(
        "HasDependents",
        &format!(
            "{} point group(s) list point {number}: {names}; send cascade:true to \
             remove the point from them in the same undo step",
            listed.len()
        ),
        errors,
    )
}

// ------------------------------------------------------- shared checks

/// The item's object: a hexadecimal handle text that names an entity or
/// object of a registered kind.
fn ref_of(map: &serde_json::Map<String, Value>) -> Result<Handle, OpItemOutcome> {
    let Some(text) = map.get("ref").and_then(Value::as_str) else {
        return Err(refused(
            "InvalidRequest",
            "the item takes \"ref\" as hexadecimal handle text",
            vec![field_error(
                "/ref",
                "InvalidRef",
                "ref must be hexadecimal handle text",
            )],
        ));
    };
    super::reads::parse_handle(text).ok_or_else(|| {
        refused(
            "InvalidRequest",
            "the item takes \"ref\" as hexadecimal handle text",
            vec![field_error(
                "/ref",
                "InvalidRef",
                "the ref is not hexadecimal text",
            )],
        )
    })
}

/// The registered kind of the item's object, with the caller's right and
/// the kind's own service checked first — the order the create op judges
/// in: a caller without the capability learns that, not the kind's rules.
fn kind_of(
    plugin_id: &str,
    document: &document::Document,
    handle: Handle,
    verb: &str,
) -> Result<&'static CivilKind, OpItemOutcome> {
    let Some(kind) = super::reads::kind_of_handle(document, handle) else {
        return Err(refused(
            "UnknownHandle",
            "the ref names no entity or object of a registered kind",
            Vec::new(),
        ));
    };
    if let Err(reason) = write_allowed(plugin_id, kind.id) {
        return Err(refused(
            "WriteNotAllowed",
            &format!(
                "plugin {plugin_id:?} may not {verb} kind {:?}: {reason}",
                kind.id
            ),
            Vec::new(),
        ));
    }
    if !kind.writable {
        return Err(refused(
            "NotWritable",
            &format!(
                "kind {:?} is read-only in this version; the host does not serve \
                 writes for it",
                kind.id
            ),
            Vec::new(),
        ));
    }
    Ok(kind)
}

/// The drawing revision the item expects: required, an unsigned number, and
/// the current one — a mismatch refuses the item with `Conflict` naming
/// both revisions.
fn expected_revision(
    map: &serde_json::Map<String, Value>,
    revision: u64,
) -> Result<(), OpItemOutcome> {
    let Some(expected) = map.get("expected_rev") else {
        return Err(refused(
            "InvalidRequest",
            "the item names the drawing revision it expects",
            vec![field_error(
                "/expected_rev",
                "MissingField",
                "expected_rev is required and must be the drawing revision as an \
                 unsigned number",
            )],
        ));
    };
    let Some(expected) = expected.as_u64() else {
        return Err(refused(
            "InvalidRequest",
            "\"expected_rev\" is the drawing revision as an unsigned number",
            vec![field_error(
                "/expected_rev",
                "InvalidRevision",
                "expected_rev must be an unsigned number",
            )],
        ));
    };
    if expected != revision {
        return Err(refused(
            "Conflict",
            &format!(
                "the item expects revision {expected}; the drawing is at revision \
                 {revision}"
            ),
            Vec::new(),
        ));
    }
    Ok(())
}

/// The item's writes: a non-empty list.
fn writes_of(map: &serde_json::Map<String, Value>) -> Result<&Vec<Value>, OpItemOutcome> {
    let Some(writes) = map.get("writes").and_then(Value::as_array) else {
        return Err(refused(
            "InvalidRequest",
            "update takes \"writes\" as a list of {\"op\":\"set\",\"path\",\"value\"} \
             objects",
            vec![field_error(
                "/writes",
                "MissingField",
                "writes must be a list of write objects",
            )],
        ));
    };
    if writes.is_empty() {
        return Err(refused(
            "InvalidRequest",
            "an update item needs at least one write",
            vec![field_error(
                "/writes",
                "MissingField",
                "name at least one write",
            )],
        ));
    }
    Ok(writes)
}

/// One write against the kind's catalog: only `op: "set"` is served, the
/// path must be a writable `/civil` field, and the value is checked with
/// the field's own rule. A path outside the `/civil` part is classified the
/// way the create op classifies its params keys.
fn write_of<'a>(
    record: &std::collections::BTreeMap<String, bool>,
    kind: &CivilKind,
    write: &'a Value,
    index: usize,
    errors: &mut Vec<OpFieldError>,
    sets: &mut Vec<(&'static str, &'a Value)>,
) {
    let at = |code: &str, message: &str| field_error(&format!("/writes/{index}"), code, message);
    let Some(item) = write.as_object() else {
        errors.push(at(
            "InvalidValue",
            "every write is an object with \"op\", \"path\" and \"value\"",
        ));
        return;
    };
    for key in item
        .keys()
        .filter(|key| !matches!(key.as_str(), "op" | "path" | "value"))
    {
        errors.push(field_error(
            &format!("/writes/{index}/{key}"),
            "UnknownKey",
            "a write takes no keys but \"op\", \"path\" and \"value\"",
        ));
    }
    match item.get("op").and_then(Value::as_str) {
        Some("set") => {}
        Some(other) => errors.push(field_error(
            &format!("/writes/{index}/op"),
            "UnsupportedOp",
            &format!("only op \"set\" is served in this version, not {other:?}"),
        )),
        None => errors.push(at("MissingField", "every write names its op")),
    }
    let Some(path) = item.get("path").and_then(Value::as_str) else {
        errors.push(at("MissingField", "every write names its path"));
        return;
    };
    if let Some(param) = kind.civil.iter().find(|param| param.path == path) {
        if !param.writable {
            errors.push(field_error(
                path,
                "ReadOnlyField",
                "the catalog marks this field read-only; the host assigns or \
                 derives it",
            ));
            return;
        }
        match item.get("value") {
            Some(value) => sets.push((param.path, value)),
            None => errors.push(field_error(
                path,
                "MissingField",
                "a set write carries the value it sets",
            )),
        }
        return;
    }
    let (code, message) = if is_host_assigned_path(path) {
        (
            "HostAssignedField",
            "the host assigns this field; it cannot be written",
        )
    } else {
        match record.get(path) {
            Some(true) => (
                "NotServedByUpdate",
                "update takes the kind's /civil fields; this record field is not a \
                 write target in this version",
            ),
            _ => (
                "UnknownField",
                "the kind's catalog does not list this field",
            ),
        }
    };
    errors.push(field_error(path, code, message));
}

// ---------------------------------------------------- the point change

/// The COGO point's change arguments: the point's current values (read from
/// the drawing's point database — a ref whose number the database does not
/// carry is refused) and the writes, each value checked against what the
/// host's change and naming functions would refuse while applying, with
/// the comparisons they use (a name in any case).
fn cogo_point_update(
    errors: &mut Vec<OpFieldError>,
    sets: &[(&str, &Value)],
    document: &document::Document,
    handle: Handle,
    overlay: &Overlay,
) -> (PointNow, PointSet) {
    const MOST_NUMBERS: u32 = i32::MAX as u32;
    let unknown = || {
        field_error(
            "/ref",
            "UnknownPoint",
            "the point is not in the drawing's point database",
        )
    };
    let Some(record_number) = point_number_of(document, handle) else {
        errors.push(unknown());
        return (empty_point(), PointSet::default());
    };
    let points = crate::plugin::writes::stored_points(document);
    let Some(current) = points.iter().find(|point| point.number == record_number) else {
        errors.push(unknown());
        return (empty_point(), PointSet::default());
    };
    let now = PointNow {
        number: current.number,
        position: [current.position.x, current.position.y, current.position.z],
        description: current.description.clone(),
    };
    let mut set = PointSet::default();
    for (path, value) in sets {
        match *path {
            "/civil/number" => match value.as_u64().and_then(|n| u32::try_from(n).ok()) {
                Some(n @ 1..=MOST_NUMBERS) => {
                    // The point's own number is a no-op write, not a claim.
                    if n != now.number {
                        if points.iter().any(|point| point.number == n) {
                            errors.push(field_error(
                                path,
                                "NumberInUse",
                                &format!(
                                    "point number {n} already exists in the drawing's \
                                     point database"
                                ),
                            ));
                        } else {
                            set.number = Some(n);
                            renumber_group_check(errors, document, overlay, now.number, n);
                        }
                    }
                }
                _ => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "number must be a whole number from 1 to 2147483647",
                )),
            },
            "/civil/position" => match position_value(value) {
                Ok(point) => set.position = Some(point),
                Err(message) => errors.push(field_error(path, "InvalidValue", &message)),
            },
            "/civil/description" => match optional_text(value) {
                Some(text) => set.description = Some(text),
                None => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "description must be text or null",
                )),
            },
            "/civil/name" => match optional_text(value) {
                Some(None) => set.name = Some(None),
                Some(Some(text)) => {
                    if text.trim().is_empty() {
                        errors.push(field_error(
                            path,
                            "InvalidValue",
                            "a point name needs text that is not blank",
                        ));
                    } else if points.iter().any(|point| {
                        point.number != now.number
                            && point
                                .name
                                .as_deref()
                                .is_some_and(|taken| taken.eq_ignore_ascii_case(&text))
                    }) {
                        errors.push(field_error(
                            path,
                            "NameInUse",
                            &format!("a point named {text:?} already exists"),
                        ));
                    } else {
                        set.name = Some(Some(text));
                    }
                }
                None => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "name must be text or null",
                )),
            },
            _ => unreachable!("a served cogo_point field the kind does not list"),
        }
    }
    (now, set)
}

/// The renumber's effect on the named groups: the host's point write
/// re-resolves every point group's member list against the database it
/// leaves, silently dropping the numbers no point carries — so the old
/// number leaves the groups that list the point. A group the renumber
/// would leave without members refuses the item, the same rule the
/// member-list writes and the cascade follow; the groups that keep other
/// members simply lose the old number, as the host does itself.
fn renumber_group_check(
    errors: &mut Vec<OpFieldError>,
    document: &document::Document,
    overlay: &Overlay,
    old: u32,
    new: u32,
) {
    for (handle, _) in named_groups(document) {
        let Some(now) = overlay.group_now(document, handle) else {
            continue;
        };
        if !now.numbers.contains(&old) {
            continue;
        }
        if now.numbers.iter().all(|&n| n == old) {
            errors.push(field_error(
                "/civil/number",
                "GroupWouldEmpty",
                &format!(
                    "renumbering point {old} to {new} leaves point group {:?} without \
                     members: the host's writer re-resolves the member lists of the \
                     groups that list the point",
                    now.name
                ),
            ));
        }
    }
}

/// A point's values when the validation already refused the item.
fn empty_point() -> PointNow {
    PointNow {
        number: 0,
        position: [0.0; 3],
        description: None,
    }
}

/// An optional text value as the reads serve it: text, or `null` for none.
fn optional_text(value: &Value) -> Option<Option<String>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => Some(Some(text.clone())),
        _ => None,
    }
}

/// The number an `AECC_COGO_POINT` record carries, from the record the way
/// the reads and the host's own point functions read it.
fn point_number_of(document: &document::Document, handle: Handle) -> Option<u32> {
    match document.get_entity(handle) {
        Some(EntityType::Extended(extended)) => match &extended.data {
            ExtendedEntityData::Civil(data) => data.cogo_point_number(),
            _ => None,
        },
        _ => None,
    }
}

// ------------------------------------------------------ the group change

/// The point group's change arguments: the group's record values as the
/// earlier items of the request leave them, and the writes, each value
/// checked against what the host's point-group setter would refuse while
/// applying — with the comparisons it uses (a name in any case; it refuses
/// only the empty name). The automatic group is refused: it is not a named
/// group, and the host's setter rewrites named groups only. A member
/// number must be one the earlier items leave alive — a number they remove
/// or renumber away would be dropped by the setter's own resolution and
/// leave the group poorer than the item asked.
fn point_group_update(
    errors: &mut Vec<OpFieldError>,
    sets: &[(&str, &Value)],
    document: &document::Document,
    handle: Handle,
    overlay: &Overlay,
) -> (GroupNow, GroupSet) {
    const MOST_NUMBERS: u32 = i32::MAX as u32;
    let Some(object) = group_record(document, handle) else {
        errors.push(field_error(
            "/ref",
            "UnknownHandle",
            "the ref names no point group record",
        ));
        return (empty_group(), GroupSet::default());
    };
    let decoded = object.decode();
    if decoded.strings.iter().any(|s| s == "AeccImpAllPointsPG") {
        errors.push(field_error(
            "/ref",
            "AutomaticGroup",
            "the automatic group _All Points is not a named point group; the \
             host's setter refuses it",
        ));
        return (empty_group(), GroupSet::default());
    }
    if decoded
        .strings
        .first()
        .filter(|name| !name.is_empty())
        .is_none()
    {
        errors.push(field_error(
            "/ref",
            "UnknownHandle",
            "the group's record carries no name the host's setter can keep",
        ));
        return (empty_group(), GroupSet::default());
    }
    // The writer rewrites the group through the drawing's point-group node
    // and refuses what it cannot rewrite there: a record the node does not
    // list, and one that carries overrides. Both are refused here.
    if !group_registered_in_node(document, handle) {
        errors.push(field_error(
            "/ref",
            "GroupUnregistered",
            "the group's record is not listed in the drawing's point-group node; \
             the host's setter refuses it as not a named point group",
        ));
        return (empty_group(), GroupSet::default());
    }
    match object.point_group_overrides() {
        None => {
            errors.push(field_error(
                "/ref",
                "GroupUnwritable",
                "the group's record is not of the form the host's setter rewrites",
            ));
            return (empty_group(), GroupSet::default());
        }
        Some(overrides) => {
            let has_overrides = overrides.point_style.is_some()
                || overrides.label_style.is_some()
                || overrides.elevation.is_some()
                || overrides.raw_description.is_some()
                || overrides.locked
                || !matches!(
                    overrides.classification,
                    document::classes::civil::PointGroupClassification::None
                );
            if has_overrides {
                errors.push(field_error(
                    "/ref",
                    "GroupOverrides",
                    "the group carries overrides (a lock, a style, an elevation, \
                     a raw description or a classification); the host's setter \
                     would drop them, so the group cannot be changed through \
                     this API in this version",
                ));
                return (empty_group(), GroupSet::default());
            }
        }
    }
    let Some(now) = overlay.group_now(document, handle) else {
        errors.push(field_error(
            "/ref",
            "UnknownHandle",
            "the ref names no point group record",
        ));
        return (empty_group(), GroupSet::default());
    };
    let mut set = GroupSet::default();
    for (path, value) in sets {
        match *path {
            "/civil/name" => match value.as_str() {
                Some(text) if !text.is_empty() => {
                    if text.eq_ignore_ascii_case("_All Points") {
                        errors.push(field_error(
                            path,
                            "InvalidValue",
                            "\"_All Points\" is the drawing's automatic group; no \
                             group may take its name",
                        ));
                    } else if named_groups(document)
                        .iter()
                        .any(|(group, taken)| *group != handle && taken.eq_ignore_ascii_case(text))
                    {
                        errors.push(field_error(
                            path,
                            "NameInUse",
                            &format!("a point group named {text:?} already exists"),
                        ));
                    } else {
                        set.name = Some(text.to_owned());
                    }
                }
                Some(_) => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "name must be text that is not empty",
                )),
                None => errors.push(field_error(path, "InvalidValue", "name must be text")),
            },
            "/civil/description" => match optional_text(value) {
                Some(text) => set.description = Some(text),
                None => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "description must be text or null",
                )),
            },
            "/civil/point_numbers" => match value.as_array() {
                Some(list) => {
                    let mut numbers = Vec::with_capacity(list.len());
                    for number in list {
                        match number.as_u64().and_then(|n| u32::try_from(n).ok()) {
                            Some(n @ 1..=MOST_NUMBERS) => numbers.push(n),
                            _ => errors.push(field_error(
                                path,
                                "InvalidValue",
                                "every member number must be a whole number from 1 to \
                                 2147483647",
                            )),
                        }
                    }
                    if numbers.is_empty() {
                        errors.push(field_error(
                            path,
                            "MissingField",
                            "a point group needs at least one member number",
                        ));
                    } else {
                        let alive = overlay.alive_numbers(document);
                        for number in &numbers {
                            if !alive.contains(number) {
                                let stored = point_number_is_stored(document, *number);
                                let message = if stored {
                                    format!(
                                        "no point carries number {number} after the \
                                         earlier items of this request"
                                    )
                                } else {
                                    format!(
                                        "point number {number} does not exist in the \
                                         drawing's point database"
                                    )
                                };
                                errors.push(field_error(path, "UnknownPoint", &message));
                            }
                        }
                    }
                    if !numbers.is_empty() {
                        // The stored member list is a set: the setter
                        // resolves it against the drawing's points and
                        // keeps no order or repeat an item could change. A
                        // list equal to what the group carries — reordered,
                        // repeated — is a no-op write like the point's own
                        // number: the item claims no change it does not
                        // make, and a request whose writes all come out
                        // this way lands no undo step.
                        let mut requested = numbers.clone();
                        requested.sort_unstable();
                        requested.dedup();
                        let mut carried = now.numbers.clone();
                        carried.sort_unstable();
                        carried.dedup();
                        if requested != carried {
                            set.numbers = Some(numbers);
                        }
                    }
                }
                None => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "point_numbers must be a list of numbers",
                )),
            },
            _ => unreachable!("a served point_group field the kind does not list"),
        }
    }
    // A member list the item does not write is the one the earlier items
    // leave; the setter refuses an empty one, so the item is refused here
    // instead of failing while it is applied.
    if set.numbers.is_none() && now.numbers.is_empty() {
        errors.push(field_error(
            "/ref",
            "GroupWouldEmpty",
            &format!(
                "the earlier items of this request leave point group {:?} without \
                 members and the host's setter refuses an empty member list",
                now.name
            ),
        ));
    }
    (now, set)
}

/// Whether the drawing's point database carries the number as stored —
/// for the message that tells a number the item's earlier items took away
/// from one a number the drawing does not have at all.
fn point_number_is_stored(document: &document::Document, number: u32) -> bool {
    crate::plugin::writes::stored_points(document)
        .iter()
        .any(|point| point.number == number)
}

/// A group's values when the validation already refused the item.
fn empty_group() -> GroupNow {
    GroupNow {
        name: String::new(),
        description: String::new(),
        numbers: Vec::new(),
    }
}

/// The `AECC_POINT_PG` record `handle` names, when it is one.
fn group_record(
    document: &document::Document,
    handle: Handle,
) -> Option<&document::classes::ToolsetObject> {
    match document.objects.get(&handle) {
        Some(document::objects::ObjectType::Civil(record)) if record.dxf_name == "AECC_POINT_PG" => {
            Some(record)
        }
        _ => None,
    }
}

/// Whether the drawing's point-group node lists `handle` — the membership
/// the host's setter looks the group up by before it rewrites it.
fn group_registered_in_node(document: &document::Document, handle: Handle) -> bool {
    document.objects.values().any(|object| match object {
        document::objects::ObjectType::Civil(record)
            if record.dxf_name == "AECC_POINT_GROUP_NODE" =>
        {
            record.decode().handles.contains(&handle.value())
        }
        _ => false,
    })
}

/// The drawing's named point groups with their names — the automatic group
/// left out, the way the reads serve the kind's identity names.
fn named_groups(document: &document::Document) -> Vec<(Handle, String)> {
    document
        .objects
        .values()
        .filter_map(|object| match object {
            document::objects::ObjectType::Civil(record) if record.dxf_name == "AECC_POINT_PG" => {
                let decoded = record.decode();
                if decoded.strings.iter().any(|s| s == "AeccImpAllPointsPG") {
                    return None;
                }
                Some((
                    record.handle,
                    decoded
                        .strings
                        .first()
                        .filter(|name| !name.is_empty())
                        .cloned()
                        .unwrap_or_default(),
                ))
            }
            _ => None,
        })
        .collect()
}

// -------------------------------------------------- the request driver

/// Serves a well-formed request of one write op: the registry rules first,
/// then the op's undo plan and (for the change op) the total write cap,
/// then the items — all validated, with the cross-item rules applied — and
/// then the items that pass are applied, all-or-nothing per request or
/// best-effort, inside one undo step or inside the plugin's open group the
/// request joins. `Err` refuses the request as a whole.
fn mutate(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
    op: Op,
) -> Result<OpResponse, String> {
    match ops::check_registry_rules(request) {
        Ok(None) => {}
        Ok(Some(refusal)) => return Ok(refusal),
        Err(message) => return Err(message),
    }
    // The boundary's nested-write cap: all `set` writes of the request
    // together (the delete op carries no nested list).
    if op == Op::Update {
        let writes: usize = request
            .items
            .iter()
            .filter_map(|item| {
                serde_json::from_str::<Value>(&item.args_json)
                    .ok()
                    .and_then(|value| value.get("writes").and_then(Value::as_array).map(Vec::len))
            })
            .sum();
        if writes > MAX_UPDATE_WRITES {
            let message = format!(
                "the request carries {writes} writes, more than the \
                 {MAX_UPDATE_WRITES} one request may carry"
            );
            return Ok(OpResponse {
                request_id: request.request_id,
                results: request
                    .items
                    .iter()
                    .map(|item| OpItemResult {
                        item_id: item.item_id,
                        outcome: refused("TooManyWrites", &message, Vec::new()),
                    })
                    .collect(),
                undo_step: None,
            });
        }
    }
    // A rule that makes the request unappliable answers every item the same
    // way; nothing runs and no undo step opens.
    let join = match undo_plan(context, request) {
        UndoPlan::Refuse(code, message) => {
            return Ok(OpResponse {
                request_id: request.request_id,
                results: request
                    .items
                    .iter()
                    .map(|item| OpItemResult {
                        item_id: item.item_id,
                        outcome: refused(code, message, Vec::new()),
                    })
                    .collect(),
                undo_step: None,
            });
        }
        UndoPlan::Own => None,
        UndoPlan::Join => Some(()),
    };
    let best_effort = request.apply == ops::OpApply::BestEffort;
    let document = context.session.document();
    let revision = context.session.revision();
    // Every item is validated before anything is changed. The items are
    // judged in request order against the overlay the items that apply
    // build, so a later item is checked against the drawing as its earlier
    // applied siblings leave it. All-or-nothing judges every item against
    // the overlay of all the items before it (the request applies as a
    // whole or not at all); best-effort judges each item against the items
    // that will apply — an item a later refusal voids was never applied, so
    // it leaves nothing behind — and keeps the refusals beside the items
    // that apply.
    let unrun = || refused("InternalError", "the item did not run", Vec::new());
    let mut judged: Vec<(u32, Result<Task, OpItemOutcome>)> =
        Vec::with_capacity(request.items.len());
    let mut overlay = Overlay::default();
    let held = crate::plugin::writes::JudgedPoints::hold(document);
    for item in &request.items {
        let verdict = judge_item(
            op,
            context.plugin_id,
            document,
            revision,
            &item.args_json,
            &overlay,
        );
        if let Ok(task) = &verdict {
            overlay.record(task);
        }
        judged.push((item.item_id, verdict));
    }
    cross_item_rules(&mut judged);
    drop(held);
    if !best_effort && judged.iter().any(|(_, outcome)| outcome.is_err()) {
        let results = judged
            .into_iter()
            .map(|(item_id, outcome)| OpItemResult {
                item_id,
                outcome: match outcome {
                    Err(refusal) => refusal,
                    Ok(_) => refused(
                        "RequestNotApplied",
                        "the request is all-or-nothing and another item was refused; \
                         nothing was applied",
                        Vec::new(),
                    ),
                },
            })
            .collect();
        return Ok(OpResponse {
            request_id: request.request_id,
            results,
            undo_step: None,
        });
    }
    // The joined request's probe: the entity images its applying tasks
    // name, taken before the writes run, compared against the history's own
    // criterion afterwards. The gesture's step identifier is allocated now
    // that the request is known to apply something — a request refused in
    // full must not use one up.
    let probe: Vec<(Handle, Option<std::sync::Arc<EntityType>>)> = if join.is_some() {
        let handles: Vec<Handle> = judged
            .iter()
            .filter_map(|(_, outcome)| outcome.as_ref().ok().map(|task| task.handle()))
            .collect();
        context.session.op_entity_probe(&handles)
    } else {
        Vec::new()
    };
    let join_step = join.as_ref().and_then(|()| {
        crate::plugin::writes::allocate_join_step(context.session).map(|step_id| {
            (step_id, crate::plugin::writes::open_group_label(context.session).unwrap_or_default())
        })
    });
    // The refusals of the items that do not apply, kept beside the items
    // that do (the apply loop consumes the verdicts as it runs).
    let refusals: std::collections::HashMap<usize, OpItemOutcome> = judged
        .iter()
        .enumerate()
        .filter_map(|(index, (_, outcome))| {
            outcome.as_ref().err().map(|refusal| (index, refusal.clone()))
        })
        .collect();
    // The items that passed: apply inside the undo group, in request order.
    // An application that fails anyway (the checks above make an
    // input-caused failure impossible) is answered as a failure on the
    // items that did not apply: a request that owns its group and is
    // all-or-nothing is rolled back first, so nothing of it is left, while
    // a best-effort request keeps the items applied before the failure (its
    // contract) and a request that joined the plugin's open group cannot
    // roll back without undoing the whole gesture's step, so it keeps them
    // too.
    let steps_before = context.session.undo_stack_len();
    if join.is_none() {
        let label = request
            .undo
            .as_ref()
            .map(|undo| undo.label.clone())
            .unwrap_or_default();
        context.session.begin_undo_group(&label);
    }
    let mut applied: Vec<(usize, Applied)> = Vec::new();
    let mut changes: Vec<(Handle, crate::scene::ChangeKind)> = Vec::new();
    let mut failure: Option<(usize, String)> = None;
    let mut index = 0;
    while index < judged.len() {
        // A run of point moves and renames is written in one pass: the
        // point database is read and written once for the run, not once
        // per point.
        let run = move_run(&judged, index);
        if run > 1 {
            let tasks: Vec<UpdatePoint> = judged[index..index + run]
                .iter_mut()
                .map(|(_, outcome)| match std::mem::replace(outcome, Err(unrun())) {
                    Ok(Task::UpdatePoint(task)) => task,
                    _ => unreachable!("a run holds point changes only"),
                })
                .collect();
            match apply_moves(context, tasks, &mut changes) {
                Ok(done) => applied.extend(done.into_iter().enumerate().map(|(at, d)| (index + at, d))),
                Err(message) => {
                    failure = Some((index, message));
                    break;
                }
            }
            index += run;
            continue;
        }
        let at = index;
        index += 1;
        let taken = std::mem::replace(&mut judged[at].1, Err(unrun()));
        let Ok(task) = taken else {
            continue;
        };
        match task.apply(context, &mut changes) {
            Ok(done) => applied.push((at, done)),
            Err(message) => {
                failure = Some((at, message));
                break;
            }
        }
    }
    if let Some((_, message)) = failure {
        let joined = join.is_some();
        if !joined && !best_effort {
            context.session.op_write_rollback();
            return Ok(OpResponse {
                request_id: request.request_id,
                results: request
                    .items
                    .iter()
                    .map(|item| OpItemResult {
                        item_id: item.item_id,
                        outcome: refused(
                            op.failure_code(),
                            &format!(
                                "the request was rolled back and nothing was applied: \
                                 {message}"
                            ),
                            Vec::new(),
                        ),
                    })
                    .collect(),
                undo_step: None,
            });
        }
        // The items applied before the failure keep their changes; the
        // failing item and the items after it are refused with the reason.
        // The tab hears about the applied changes like on the success path,
        // and the group's step is named when the group holds changes.
        if !changes.is_empty() {
            context.session.op_write_refresh(&changes);
        }
        let holds_changes = join.is_some()
            && (context.session.op_entity_probe_changed(&probe)
                || context.session.op_pending_holds_changes());
        let revision = context.session.revision();
        let refusal = refused(
            op.failure_code(),
            &format!(
                "the write failed while it was applied and the request keeps the \
                 items applied before it: {message}"
            ),
            Vec::new(),
        );
        let step = match (&join, &join_step) {
            (Some(()), Some((step_id, label))) if holds_changes => Some(OpUndoStep {
                step_id: *step_id,
                label: label.clone(),
            }),
            _ => None,
        };
        return Ok(OpResponse {
            request_id: request.request_id,
            results: request
                .items
                .iter()
                .enumerate()
                .map(|(index, item)| OpItemResult {
                    item_id: item.item_id,
                    outcome: match applied.iter().find(|(made, _)| *made == index) {
                        Some((_, done)) => OpItemOutcome::Applied {
                            summary_json: summary(op, done, revision),
                        },
                        None => refusal.clone(),
                    },
                })
                .collect(),
            undo_step: step,
        });
    }
    if join.is_none() {
        context.session.end_undo_group();
    }
    // The history drops a group that closed without a change, so a request
    // that owns its group asks it whether the step landed. A joined request
    // cannot ask for the landing (the group's step has not closed): it asks
    // the history's own criterion instead — its entity probe against the
    // images the request started from, and the open pending's comparison
    // against the snapshot the scope took — so the answer names the
    // gesture's step exactly when the group will land one, for a write the
    // host re-resolves to the stored values as for one that changes them.
    let stepped = if join.is_some() {
        context.session.op_entity_probe_changed(&probe)
            || context.session.op_pending_holds_changes()
    } else {
        context.session.undo_stack_len() > steps_before
    };
    context.session.op_write_refresh(&changes);
    // The revision the summaries report is the drawing's after the step
    // closed: the value a following `entity.get` answers with.
    let revision = context.session.revision();
    let results = judged
        .into_iter()
        .enumerate()
        .map(|(index, (item_id, _))| {
            // Every item that passed validation is applied here; a
            // best-effort refusal keeps its own reason (kept beside the
            // items before the apply loop ran).
            match applied.iter().find(|(made, _)| *made == index) {
                Some((_, done)) => OpItemResult {
                    item_id,
                    outcome: OpItemOutcome::Applied {
                        summary_json: summary(op, done, revision),
                    },
                },
                None => OpItemResult {
                    item_id,
                    outcome: refusals
                        .get(&index)
                        .cloned()
                        // Unreachable while every validated item is applied;
                        // this arm only keeps the match total.
                        .unwrap_or_else(unrun),
                },
            }
        })
        .collect();
    let undo_step = match (&join, &join_step) {
        (Some(()), Some((step_id, label))) => stepped.then(|| OpUndoStep {
            step_id: *step_id,
            label: label.clone(),
        }),
        _ => (stepped && !applied.is_empty()).then(|| OpUndoStep {
            step_id: next_step_id(),
            label: request
                .undo
                .as_ref()
                .map(|undo| undo.label.clone())
                .unwrap_or_default(),
        }),
    };
    Ok(OpResponse {
        request_id: request.request_id,
        results,
        undo_step,
    })
}

// -------------------------------------------------- the cross-item rules

/// The rules between the items of one request, checked with the
/// comparisons the host's own writers use, so no combination passes
/// validation and then fails while applying: two items cannot touch the
/// same object (`ref` named twice — a point updated and deleted in one
/// request cannot arise, one request drives one op), and two items cannot
/// claim the same new point number or the same new point or group name.
/// The later claim carries the refusal.
fn cross_item_rules(judged: &mut [(u32, Result<Task, OpItemOutcome>)]) {
    let mut handles: Vec<Handle> = Vec::new();
    let mut numbers: Vec<u32> = Vec::new();
    let mut point_names: Vec<String> = Vec::new();
    let mut group_names: Vec<String> = Vec::new();
    for (_, outcome) in judged.iter_mut() {
        let taken = std::mem::replace(
            outcome,
            Err(refused("InternalError", "the item did not run", Vec::new())),
        );
        let task = match taken {
            Err(refusal) => {
                *outcome = Err(refusal);
                continue;
            }
            Ok(task) => task,
        };
        let handle = task.handle();
        let (number, point_name, group_name) = task.claims();
        // Point names and group names clash in any case, as the host's own
        // setters compare them; numbers are exact.
        let clash = |claimed: Option<&String>, taken: &[String]| {
            claimed
                .is_some_and(|claimed| taken.iter().any(|name| name.eq_ignore_ascii_case(claimed)))
        };
        let refusal: Option<(&'static str, String)> = if handles.contains(&handle) {
            Some((
                "/ref",
                format!(
                    "the object {:X} is already an item of this request",
                    handle.value()
                ),
            ))
        } else if number.is_some_and(|claimed| numbers.contains(&claimed)) {
            let claimed = number.unwrap_or_default();
            Some((
                "/civil/number",
                format!("point number {claimed} is already an item of this request"),
            ))
        } else if clash(point_name.as_ref(), &point_names) {
            let claimed = point_name.clone().unwrap_or_default();
            Some((
                "/civil/name",
                format!("a point named {claimed:?} is already an item of this request"),
            ))
        } else if clash(group_name.as_ref(), &group_names) {
            let claimed = group_name.clone().unwrap_or_default();
            Some((
                "/civil/name",
                format!("a point group named {claimed:?} is already an item of this request"),
            ))
        } else {
            None
        };
        // The item's claims are taken from here on, whether it applied or
        // was refused as a clash.
        handles.push(handle);
        if let Some(number) = number {
            numbers.push(number);
        }
        if let Some(name) = point_name {
            point_names.push(name);
        }
        if let Some(name) = group_name {
            group_names.push(name);
        }
        *outcome = match refusal {
            Some((path, message)) => Err(refused(
                "InvalidParams",
                &message,
                vec![field_error(path, "DuplicateInRequest", &message)],
            )),
            None => Ok(task),
        };
    }
}

// -------------------------------------------------------------- refusals

/// One rejected item with a reason and field errors (texts are clipped to
/// the frame cap).
fn refused(code: &str, message: &str, field_errors: Vec<OpFieldError>) -> OpItemOutcome {
    OpItemOutcome::Rejected {
        code: ops::clip_text(code),
        message: ops::clip_text(message),
        field_errors,
    }
}

/// One field error naming `path`.
fn field_error(path: &str, code: &str, message: &str) -> OpFieldError {
    OpFieldError {
        path: ops::clip_text(path),
        code: ops::clip_text(code),
        message: ops::clip_text(message),
    }
}

/// Field errors for every argument key the op does not take (at most
/// [`MAX_OP_FIELD_ERRORS`] of them), the way the reads refuse unknown keys.
fn unknown_key_errors(map: &serde_json::Map<String, Value>, allowed: &[&str]) -> Vec<OpFieldError> {
    map.keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .take(MAX_OP_FIELD_ERRORS)
        .map(|key| {
            field_error(
                &format!("/{key}"),
                "UnknownKey",
                "the op takes no such argument",
            )
        })
        .collect()
}

// ----------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::plugin_host::HostSession;
    use crate::app::OpenCADStudio;
    use ocs_plugin_api::ops::{OpApply, OpItem, OpUndo, OpUndoMode};

    const CALLER: &str = "test.civil.plugin";
    const CAPABLE_DECLARATIONS: &str = concat!(
        r#"{"capabilities":["entity.write.cogo_point@1""#,
        r#","entity.write.point_group@1","entity.write.tin_surface@1""#,
        r#","entity.write.alignment@1"]}"#,
    );

    /// A session over a fresh test document, handed to `f` with the calling
    /// plugin authenticated as [`CALLER`], whose declarations hold every
    /// write capability of this version.
    fn with_capable_caller(f: impl FnOnce(&mut HostSession<'_>)) {
        let _guard = crate::plugin::writes::install_test_declarations(CALLER, CAPABLE_DECLARATIONS);
        let mut app = OpenCADStudio::new_for_test();
        let mut host = HostSession::new(&mut app, 0);
        f(&mut host);
    }

    fn context<'a, 'h>(session: &'a mut HostSession<'h>) -> OpContext<'a, 'h> {
        OpContext {
            plugin_id: CALLER,
            session,
        }
    }

    fn update_request(items: &[&str]) -> OpRequest {
        OpRequest {
            request_id: 91,
            op_id: ops::OP_UPDATE.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin change".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items: items
                .iter()
                .enumerate()
                .map(|(item_id, args_json)| OpItem {
                    item_id: item_id as u32,
                    args_json: (*args_json).to_owned(),
                })
                .collect(),
        }
    }

    /// An update request that asks best-effort application.
    fn best_effort_update(items: &[&str]) -> OpRequest {
        let mut request = update_request(items);
        request.apply = OpApply::BestEffort;
        request
    }

    /// An update request that joins the plugin's open undo group.
    fn joined_update(items: &[&str]) -> OpRequest {
        let mut request = update_request(items);
        request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
        request
    }

    fn delete_request(items: &[&str]) -> OpRequest {
        let mut request = update_request(items);
        request.op_id = ops::OP_DELETE.to_owned();
        request.undo.as_mut().unwrap().label = "Plugin delete".to_owned();
        request
    }

    fn run_update(host: &mut HostSession<'_>, request: &OpRequest) -> OpResponse {
        let mut context = context(host);
        entity_update(&mut context, request).expect("the op serves the request")
    }

    fn run_delete(host: &mut HostSession<'_>, request: &OpRequest) -> OpResponse {
        let mut context = context(host);
        entity_delete(&mut context, request).expect("the op serves the request")
    }

    /// Runs one create item through the create op.
    fn create_response(host: &mut HostSession<'_>, args: &str) -> OpResponse {
        let mut context = context(host);
        crate::plugin::writes::entity_create(
            &mut context,
            &OpRequest {
                request_id: 93,
                op_id: ops::OP_CREATE.to_owned(),
                undo: Some(OpUndo {
                    label: "test create".to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json: args.to_owned(),
                }],
            },
        )
        .expect("the create serves the request")
    }

    fn summary_of(response: &OpResponse, index: usize) -> Value {
        match &response.results[index].outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str(summary_json).expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        }
    }

    fn rejection_of(response: &OpResponse, index: usize) -> (String, String, Vec<OpFieldError>) {
        match &response.results[index].outcome {
            OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            } => (code.clone(), message.clone(), field_errors.clone()),
            other => panic!("expected a refused item, got {other:?}"),
        }
    }

    /// Creates a COGO point through the create op and answers its handle.
    fn create_point(host: &mut HostSession<'_>, number: Option<u32>) -> Handle {
        let number = number
            .map(|n| format!(r#","/civil/number":{n}"#))
            .unwrap_or_default();
        let args =
            format!(r#"{{"kind":"cogo_point","params":{{"/civil/position":[10,20,30]{number}}}}}"#);
        let mut context = context(host);
        let response = crate::plugin::writes::entity_create(
            &mut context,
            &OpRequest {
                request_id: 90,
                op_id: ops::OP_CREATE.to_owned(),
                undo: Some(OpUndo {
                    label: "test point".to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json: args,
                }],
            },
        )
        .expect("the create serves the request");
        let summary = summary_of(&response, 0);
        document::Handle::new(u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap())
    }

    /// Creates a point group through the create op and answers its handle.
    fn create_group(host: &mut HostSession<'_>, name: &str, numbers: &[u32]) -> Handle {
        let list = numbers
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let args = format!(
            concat!(
                r#"{{"kind":"point_group","params":{{"/civil/name":"{name}","#,
                r#""/civil/point_numbers":[{list}]}}}}"#
            ),
            name = name,
            list = list,
        );
        let mut context = context(host);
        let response = crate::plugin::writes::entity_create(
            &mut context,
            &OpRequest {
                request_id: 92,
                op_id: ops::OP_CREATE.to_owned(),
                undo: Some(OpUndo {
                    label: "test group".to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json: args,
                }],
            },
        )
        .expect("the create serves the request");
        let summary = summary_of(&response, 0);
        document::Handle::new(u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap())
    }

    /// A `set` write naming `path` with `value`.
    fn set(path: &str, value: &str) -> String {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    }

    /// An update item for `handle` with `writes`.
    fn update_item(host: &HostSession<'_>, handle: Handle, writes: &[String]) -> String {
        let list = writes.join(",");
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{list}]}}"#,
            handle.value(),
            host.revision()
        )
    }

    /// A delete item for `handle`, expecting the drawing's current revision.
    fn delete_item(host: &HostSession<'_>, handle: Handle, cascade: bool) -> String {
        let cascade = if cascade { r#","cascade":true"# } else { "" };
        format!(
            r#"{{"ref":"{:X}","expected_rev":{}{cascade}}}"#,
            handle.value(),
            host.revision()
        )
    }

    /// The names of the drawing's named point groups, in scan order.
    fn named_group_names(host: &HostSession<'_>) -> Vec<String> {
        named_groups(host.document())
            .into_iter()
            .map(|(_, name)| name)
            .collect()
    }

    /// The numbers the group record at `handle` carries.
    fn group_numbers(host: &HostSession<'_>, handle: Handle) -> Vec<u32> {
        group_record(host.document(), handle)
            .expect("the group record")
            .point_group_numbers()
    }

    // ------------------------------------------------------- the changes

    #[test]
    fn a_point_is_changed_and_answered() {
        with_capable_caller(|host| {
            let handle = create_point(host, Some(7));
            let revision = host.revision();
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    handle,
                    &[
                        set("/civil/position", "[1,2,5]"),
                        set("/civil/description", r#""flag""#),
                        set("/civil/number", "8"),
                        set("/civil/name", r#""P eight""#),
                    ],
                )]),
            );
            let summary = summary_of(&response, 0);
            assert_eq!(summary["ref"], format!("{:X}", handle.value()));
            assert_eq!(summary["kind"], "cogo_point");
            assert_eq!(summary["rev"], host.revision());
            assert!(host.revision() > revision, "the drawing moved");
            let step = response.undo_step.as_ref().expect("one undo step");
            assert_eq!(step.label, "Plugin change");
            // The point is in the database under its new number with the
            // new values; its record carries the number.
            let points = document::classes::civil::cogo_points(host.document());
            let point = points.iter().find(|p| p.number == 8).expect("point 8");
            assert_eq!(
                (point.position.x, point.position.y, point.position.z),
                (1.0, 2.0, 5.0)
            );
            assert_eq!(point.description.as_deref(), Some("flag"));
            assert_eq!(point.name.as_deref(), Some("P eight"));
            assert!(
                points.iter().all(|p| p.number != 7),
                "the old number is free"
            );
        });
    }

    #[test]
    fn a_group_is_changed_and_answered() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let point_number = point_number_of(host.document(), point).unwrap();
            let group = create_group(host, "Testers", &[point_number]);
            // A member number the drawing does not have is refused, so a
            // group item cannot empty the group.
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    group,
                    &[set("/civil/point_numbers", "[99]")],
                )]),
            );
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "UnknownPoint");
            // A real change: the name, the description and the members.
            let other = create_point(host, Some(2));
            let second = point_number_of(host.document(), other).unwrap();
            let _ = other;
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    group,
                    &[
                        set("/civil/name", r#""Renamed""#),
                        set("/civil/description", r#""the changed ones""#),
                        set("/civil/point_numbers", &format!("[{second}]")),
                    ],
                )]),
            );
            let summary = summary_of(&response, 0);
            assert_eq!(summary["kind"], "point_group");
            assert_eq!(summary["ref"], format!("{:X}", group.value()));
            assert!(response.undo_step.is_some());
            assert_eq!(named_group_names(host), vec!["Renamed"]);
            assert_eq!(group_numbers(host, group), vec![second]);
        });
    }

    /// The automatic group is refused per item: it is not a named group,
    /// and the host's setter rewrites named groups only.
    #[test]
    fn the_automatic_group_is_refused() {
        with_capable_caller(|host| {
            create_point(host, Some(1));
            let all_points = host
                .document()
                .objects
                .values()
                .find_map(|object| match object {
                    document::objects::ObjectType::Civil(record)
                        if record.dxf_name == "AECC_POINT_PG"
                            && record
                                .decode()
                                .strings
                                .iter()
                                .any(|s| s == "AeccImpAllPointsPG") =>
                    {
                        Some(record.handle)
                    }
                    _ => None,
                })
                .expect("the automatic group exists");
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    all_points,
                    &[set("/civil/name", r#""All""#)],
                )]),
            );
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "AutomaticGroup");
            assert!(
                errors[0].message.contains("_All Points"),
                "{}",
                errors[0].message
            );
        });
    }

    // -------------------------------------------------- the write rules

    #[test]
    fn writes_that_do_not_fit_are_refused_per_item() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let group = create_group(host, "Testers", &[1]);
            let other_point = create_point(host, Some(2));
            let other_group = create_group(host, "Other", &[1]);
            let item = |args: &str| args.to_owned();
            let response = run_update(
                host,
                &update_request(&[
                    // An unknown top-level key.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/description","value":"x"}}],"#,
                            r#""from_entity":{{"ref":"1F"}}}}"#
                        ),
                        point.value(),
                        host.revision()
                    )),
                    // The op `remove` and an unknown op are refused.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"remove","#,
                            r#""path":"/civil/description"}}]}}"#
                        ),
                        point.value(),
                        host.revision()
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"insert","#,
                            r#""path":"/civil/description","value":"x"}}]}}"#
                        ),
                        point.value(),
                        host.revision()
                    )),
                    // A path the catalog does not list.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/glyph","value":"x"}}]}}"#
                        ),
                        point.value(),
                        host.revision()
                    )),
                    // A record-part field, writable in the catalog.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/common/layer","value":"Walls"}}]}}"#
                        ),
                        point.value(),
                        host.revision()
                    )),
                    // A host-assigned handle path.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/common/handle","value":"1F"}}]}}"#
                        ),
                        point.value(),
                        host.revision()
                    )),
                    // A write without its op, and one with an unknown key.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"path":"/civil/#,"#,
                            r#"description","value":"x"}}]}}"#
                        ),
                        point.value(),
                        host.revision()
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/description","value":"x","where":{{}}}}]}}"#
                        ),
                        point.value(),
                        host.revision()
                    )),
                    // No writes at all.
                    &item(&format!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[]}}"#,
                        point.value(),
                        host.revision()
                    )),
                    &item(&format!(
                        r#"{{"ref":"{:X}","expected_rev":{}}}"#,
                        point.value(),
                        host.revision()
                    )),
                    // The group's style handles stay read-only.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/point_style","value":"1F"}}]}}"#
                        ),
                        group.value(),
                        host.revision(),
                    )),
                    // A bad point value: the number 0, a number in use, a
                    // short position, a number as description, a blank name.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/number","value":0}}]}}"#
                        ),
                        point.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/number","value":1}}]}}"#
                        ),
                        other_point.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/position","value":[1,2]}}]}}"#
                        ),
                        point.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/description","value":5}}]}}"#
                        ),
                        point.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/name","value":"   "}}]}}"#
                        ),
                        point.value(),
                        host.revision(),
                    )),
                    // A bad group value: an empty name, a taken name, the
                    // automatic group's name, a member number of 0 and one
                    // the drawing does not have.
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/name","value":""}}]}}"#
                        ),
                        group.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/name","value":"testers"}}]}}"#
                        ),
                        other_group.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/name","value":"_all points"}}]}}"#
                        ),
                        group.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/point_numbers","value":[0]}}]}}"#
                        ),
                        group.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/point_numbers","value":[1,99]}}]}}"#
                        ),
                        group.value(),
                        host.revision(),
                    )),
                    &item(&format!(
                        concat!(
                            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                            r#""path":"/civil/point_numbers","value":[]}}]}}"#
                        ),
                        group.value(),
                        host.revision(),
                    )),
                ]),
            );
            let codes: Vec<String> = (0..21)
                .map(|index| rejection_of(&response, index).0)
                .collect();
            assert_eq!(codes[0], "InvalidRequest", "the unknown top-level key");
            // A write's own reasons ride InvalidParams with the field
            // error; the missing and empty writes lists ride InvalidRequest.
            for index in [
                1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
            ] {
                assert_eq!(
                    codes[index],
                    "InvalidParams",
                    "item {index}: {:?}",
                    rejection_of(&response, index)
                );
            }
            for index in [8, 9] {
                assert_eq!(codes[index], "InvalidRequest", "item {index}");
            }
            let (_, _, errors) = rejection_of(&response, 0);
            assert_eq!(errors[0].path, "/from_entity");
            let (_, _, errors) = rejection_of(&response, 1);
            assert_eq!(errors[0].code, "UnsupportedOp");
            let (_, _, errors) = rejection_of(&response, 2);
            assert_eq!(errors[0].code, "UnsupportedOp");
            let (_, _, errors) = rejection_of(&response, 3);
            assert_eq!(errors[0].code, "UnknownField");
            let (_, _, errors) = rejection_of(&response, 4);
            assert_eq!(errors[0].code, "NotServedByUpdate");
            let (_, _, errors) = rejection_of(&response, 5);
            assert_eq!(errors[0].code, "HostAssignedField");
            let (_, _, errors) = rejection_of(&response, 6);
            assert_eq!(errors[0].code, "MissingField");
            let (_, _, errors) = rejection_of(&response, 7);
            assert_eq!(errors[0].code, "UnknownKey");
            // The path names the write inside the item, not the item.
            assert_eq!(errors[0].path, "/writes/0/where");
            let (_, _, errors) = rejection_of(&response, 8);
            assert_eq!(errors[0].code, "MissingField");
            let (_, _, errors) = rejection_of(&response, 9);
            assert_eq!(errors[0].code, "MissingField");
            let (_, _, errors) = rejection_of(&response, 10);
            assert_eq!(errors[0].code, "ReadOnlyField");
            let (_, _, errors) = rejection_of(&response, 12);
            assert_eq!(errors[0].code, "NumberInUse");
            assert!(errors[0].message.contains("1"), "{}", errors[0].message);
            let (_, _, errors) = rejection_of(&response, 17);
            assert_eq!(errors[0].code, "NameInUse");
            let (_, _, errors) = rejection_of(&response, 19);
            assert_eq!(errors[0].code, "InvalidValue");
            let (_, _, errors) = rejection_of(&response, 20);
            assert_eq!(errors[0].code, "UnknownPoint");
            assert_eq!(response.undo_step, None);
            // Nothing changed: the point still carries its values.
            let points = document::classes::civil::cogo_points(host.document());
            let point = points.iter().find(|p| p.number == 1).expect("point 1");
            assert_eq!((point.position.x, point.position.y), (10.0, 20.0));
        });
    }

    #[test]
    fn the_revision_rules_are_served_per_item() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let revision = host.revision();
            let no_rev = |handle: &Handle| {
                format!(
                    concat!(
                        r#"{{"ref":"{:X}","writes":[{{"op":"set","#,
                        r#""path":"/civil/description","value":"x"}}]}}"#
                    ),
                    handle.value()
                )
            };
            let bad_rev = |handle: &Handle, rev: &str| {
                format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/description","value":"x"}}]}}"#
                    ),
                    handle.value(),
                    rev
                )
            };
            let response = run_update(host, &update_request(&[&no_rev(&point)]));
            let (code, message, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidRequest", "{message}");
            assert_eq!(errors[0].path, "/expected_rev", "{message}");
            assert_eq!(errors[0].code, "MissingField");
            let response = run_update(host, &update_request(&[&bad_rev(&point, "\"0\"")]));
            let (code, message, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidRequest", "{message}");
            assert_eq!(errors[0].code, "InvalidRevision", "{message}");
            let response = run_update(
                host,
                &update_request(&[&bad_rev(&point, &(revision + 1).to_string())]),
            );
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "Conflict");
            assert!(
                message.contains(&format!("expects revision {}", revision + 1))
                    && message.contains(&format!("at revision {revision}")),
                "{message}"
            );
            // The same rules on the delete op.
            let response = run_delete(
                host,
                &delete_request(&[&format!(r#"{{"ref":"{:X}"}}"#, point.value())]),
            );
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidRequest");
            assert_eq!(errors[0].path, "/expected_rev");
            let response = run_delete(
                host,
                &delete_request(&[&format!(
                    r#"{{"ref":"{:X}","expected_rev":99}}"#,
                    point.value()
                )]),
            );
            assert_eq!(rejection_of(&response, 0).0, "Conflict");
            assert_eq!(response.undo_step, None);
        });
    }

    #[test]
    fn kinds_without_a_change_or_delete_form_are_refused_per_item() {
        with_capable_caller(|host| {
            // The alignment kind is writable:false: refused even though the
            // caller's declarations hold its capability.
            let alignment =
                crate::plugin::reads::test_support::alignment(host.document_mut(), "AL");
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    alignment,
                    &[set("/civil/start_station", "5")],
                )]),
            );
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "NotWritable", "{message}");
            // The surface kind is writable, but no change is served for it.
            let mut context = context(host);
            let surface = crate::plugin::writes::entity_create(
                &mut context,
                &OpRequest {
                    request_id: 93,
                    op_id: ops::OP_CREATE.to_owned(),
                    undo: Some(OpUndo {
                        label: "test surface".to_owned(),
                        mode: OpUndoMode::Auto,
                    }),
                    apply: OpApply::AllOrNothing,
                    items: vec![OpItem {
                        item_id: 1,
                        args_json: r#"{"kind":"tin_surface","params":{"/civil/name":"S"}}"#
                            .to_owned(),
                    }],
                },
            )
            .unwrap();
            let surface = summary_of(&surface, 0);
            let surface = document::Handle::new(
                u64::from_str_radix(surface["ref"].as_str().unwrap(), 16).unwrap(),
            );
            let response = run_update(
                host,
                &update_request(&[&update_item(host, surface, &[set("/civil/name", r#""T""#)])]),
            );
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "NotServedByUpdate");
            assert!(message.contains("no change is served"), "{message}");
            let response = run_delete(host, &delete_request(&[&delete_item(host, surface, false)]));
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "NotServedByDelete");
            assert!(message.contains("no delete is served"), "{message}");
            // A ref that names nothing of a registered kind.
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    document::Handle::new(0x1F),
                    &[set("/civil/name", r#""x""#)],
                )]),
            );
            assert_eq!(rejection_of(&response, 0).0, "UnknownHandle");
            let response = run_update(
                host,
                &update_request(&[concat!(
                    r#"{"ref":"zz","expected_rev":0,"writes":[{"op":"set","path":"/civil/name","v"#,
                    r#"lue":"x"}]}"#
                )]),
            );
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidRequest");
            assert_eq!(errors[0].code, "InvalidRef");
            assert_eq!(response.undo_step, None);
        });
    }

    // -------------------------------------------------------- undo rules

    #[test]
    fn the_undo_rules_are_refused_per_request() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let item = update_item(host, point, &[set("/civil/description", r#""x""#)]);
            // No undo settings: a change that applies needs them.
            let mut request = update_request(&[&item]);
            request.undo = None;
            let response = run_update(host, &request);
            assert_eq!(rejection_of(&response, 0).0, "UndoRequired");
            // A blank label opens a step with no name: refused.
            let mut request = update_request(&[&item]);
            request.undo.as_mut().unwrap().label = "   ".to_owned();
            let response = run_update(host, &request);
            assert_eq!(rejection_of(&response, 0).0, "UndoLabelRequired");
            // Joining without an open group is refused with a reason.
            let mut request = update_request(&[&item]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = run_update(host, &request);
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "NoOpenGroup", "{message}");
            assert_eq!(response.undo_step, None);
        });
    }

    /// A best-effort request applies the items that pass and refuses the
    /// rest with their own reasons, in one undo step for the applied items;
    /// a request where no item applies opens no step.
    #[test]
    fn a_best_effort_request_applies_the_items_that_pass() {
        with_capable_caller(|host| {
            let first = create_point(host, Some(1));
            let second = create_point(host, Some(2));
            let revision = host.revision();
            let response = run_update(
                host,
                &best_effort_update(&[
                    &update_item(host, first, &[set("/civil/description", r#""kept""#)]),
                    // A member number the drawing does not have: refused.
                    &update_item(host, second, &[set("/civil/number", "0")]),
                    // Another valid item after the refused one applies.
                    &update_item(host, second, &[set("/civil/description", r#""too""#)]),
                ]),
            );
            assert_eq!(response.results.len(), 3);
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert_eq!(rejection_of(&response, 1).0, "InvalidParams");
            assert!(matches!(
                &response.results[2].outcome,
                OpItemOutcome::Applied { .. }
            ));
            let step = response.undo_step.as_ref().expect("one undo step");
            assert_eq!(step.label, "Plugin change");
            assert!(host.revision() > revision, "the applied items moved");
            let points = document::classes::civil::cogo_points(host.document());
            assert_eq!(
                points.iter().find(|p| p.number == 1).unwrap().description.as_deref(),
                Some("kept")
            );
            assert_eq!(
                points.iter().find(|p| p.number == 2).unwrap().description.as_deref(),
                Some("too")
            );
            // A request where no item applies opens no step.
            let steps = host.undo_stack_len();
            let response = run_update(
                host,
                &best_effort_update(&[&update_item(
                    host,
                    first,
                    &[set("/civil/number", "0")],
                )]),
            );
            assert_eq!(rejection_of(&response, 0).0, "InvalidParams");
            assert_eq!(response.undo_step, None);
            assert_eq!(host.undo_stack_len(), steps, "no step for the request");
        });
    }

    // ----------------------------------------------------- all-or-nothing

    #[test]
    fn a_request_with_one_refused_item_applies_nothing() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let revision = host.revision();
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, point, &[set("/civil/description", r#""changed""#)]),
                    // The second item names a kind no change is served for.
                    &update_item(
                        host,
                        document::Handle::new(0x1F),
                        &[set("/civil/name", r#""x""#)],
                    ),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            assert_eq!(rejection_of(&response, 1).0, "UnknownHandle");
            assert_eq!(response.undo_step, None);
            assert_eq!(host.revision(), revision, "nothing changed");
            let points = document::classes::civil::cogo_points(host.document());
            let point = points.iter().find(|p| p.number == 1).expect("point 1");
            assert_eq!(point.description, None, "the valid item was not applied");
        });
    }

    #[test]
    fn two_valid_items_land_one_undo_step() {
        with_capable_caller(|host| {
            let first = create_point(host, Some(1));
            let second = create_point(host, Some(2));
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, first, &[set("/civil/description", r#""a""#)]),
                    &update_item(host, second, &[set("/civil/description", r#""b""#)]),
                ]),
            );
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert!(matches!(
                &response.results[1].outcome,
                OpItemOutcome::Applied { .. }
            ));
            let step = response.undo_step.as_ref().expect("one undo step");
            assert_eq!(step.label, "Plugin change");
            let points = document::classes::civil::cogo_points(host.document());
            assert_eq!(
                points
                    .iter()
                    .find(|p| p.number == 1)
                    .unwrap()
                    .description
                    .as_deref(),
                Some("a")
            );
            assert_eq!(
                points
                    .iter()
                    .find(|p| p.number == 2)
                    .unwrap()
                    .description
                    .as_deref(),
                Some("b")
            );
        });
    }

    // ------------------------------------------------- the cross-item rules

    /// The addendum's rules: two items touching the same object, or
    /// claiming names or numbers that clash, are refused per item at
    /// validation — a validated request never fails while it is applied.
    #[test]
    fn the_cross_item_rules_are_refused_per_item() {
        with_capable_caller(|host| {
            let first = create_point(host, Some(1));
            let second = create_point(host, Some(2));
            let _third = create_point(host, Some(3));
            let spare = create_point(host, Some(4));
            let group_a = create_group(host, "Alpha", &[1, 3]);
            let group_b = create_group(host, "Beta", &[2, 3]);
            // The same ref named twice in one update request.
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, first, &[set("/civil/description", r#""a""#)]),
                    &update_item(host, first, &[set("/civil/description", r#""b""#)]),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "DuplicateInRequest");
            assert_eq!(errors[0].path, "/ref");
            // The same ref named twice in one delete request (the spare
            // point no group lists, so the delete's own rules pass).
            let response = run_delete(
                host,
                &delete_request(&[
                    &delete_item(host, spare, false),
                    &delete_item(host, spare, false),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "DuplicateInRequest");
            // Two groups renamed to names that differ only in case: the
            // later item is refused, as the codec compares names in any
            // case.
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, group_a, &[set("/civil/name", r#""Gamma""#)]),
                    &update_item(host, group_b, &[set("/civil/name", r#""GAMMA""#)]),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "DuplicateInRequest");
            // Two points named with names that differ only in case.
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, first, &[set("/civil/name", r#""bravo""#)]),
                    &update_item(host, second, &[set("/civil/name", r#""BRAVO""#)]),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "DuplicateInRequest");
            // A point number two items claim at once.
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, first, &[set("/civil/number", "9")]),
                    &update_item(host, second, &[set("/civil/number", "9")]),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "DuplicateInRequest");
            // A number another item frees: refused at validation against
            // the drawing, so the request never rolls back mid-apply.
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, first, &[set("/civil/number", "9")]),
                    &update_item(host, second, &[set("/civil/number", "1")]),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "NumberInUse");
            assert_eq!(response.undo_step, None);
            // Nothing was changed by any refused request.
            let mut names = named_group_names(host);
            names.sort();
            assert_eq!(names, vec!["Alpha", "Beta"]);
            assert_eq!(group_numbers(host, group_a), vec![1, 3]);
            let points = document::classes::civil::cogo_points(host.document());
            assert!(
                points.iter().any(|p| p.number == 3),
                "the third point stays"
            );
        });
    }

    // --------------------------------------------- the items' overlay rules

    /// The rule that keeps one request from damaging itself: every item is
    /// checked against the drawing as the earlier items of the same request
    /// leave it. A member list may name no number an earlier item renumbers
    /// away — the host's setter would silently drop it and leave the group
    /// poorer than the item asked.
    #[test]
    fn a_group_list_may_not_name_what_an_item_renumbers_away() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let _other = create_point(host, Some(2));
            let group = create_group(host, "G", &[1, 2]);
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, point, &[set("/civil/number", "3")]),
                    &update_item(host, group, &[set("/civil/point_numbers", "[1,2]")]),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "UnknownPoint");
            assert!(
                errors[0].message.contains("earlier items"),
                "{}",
                errors[0].message
            );
            assert_eq!(response.undo_step, None);
            // Nothing was applied: the group keeps its members and the
            // point keeps its number.
            assert_eq!(group_numbers(host, group), vec![1, 2]);
            let points = document::classes::civil::cogo_points(host.document());
            assert!(points.iter().any(|p| p.number == 1), "the point stays");
        });
    }

    /// Two cascades that both empty the same group: the second is checked
    /// against the member list the first rewrite leaves and refuses, so
    /// the group cannot end up empty or with the first removal put back.
    #[test]
    fn a_second_cascade_cannot_empty_a_group_the_first_empties() {
        with_capable_caller(|host| {
            let first = create_point(host, Some(1));
            let second = create_point(host, Some(2));
            create_group(host, "Only", &[1, 2]);
            let response = run_delete(
                host,
                &delete_request(&[
                    &delete_item(host, first, true),
                    &delete_item(host, second, true),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, message, errors) = rejection_of(&response, 1);
            assert_eq!(code, "CascadeFailed", "{message}");
            assert_eq!(errors[0].code, "GroupWouldEmpty");
            assert_eq!(response.undo_step, None);
            // Nothing was removed and the group keeps both points.
            assert!(point_number_of(host.document(), first).is_some());
            let group = named_groups(host.document())
                .into_iter()
                .find(|(_, name)| name == "Only")
                .map(|(handle, _)| handle)
                .expect("the group stays");
            assert_eq!(group_numbers(host, group), vec![1, 2]);
        });
    }

    /// Two cascades on one group with a member to spare: each rewrite is
    /// computed against the member list the earlier cascade leaves, so the
    /// second write does not put the first removal back.
    #[test]
    fn two_cascades_are_rewritten_against_the_overlay() {
        with_capable_caller(|host| {
            let first = create_point(host, Some(1));
            let second = create_point(host, Some(2));
            let _third = create_point(host, Some(3));
            let group = create_group(host, "G", &[1, 2, 3]);
            let response = run_delete(
                host,
                &delete_request(&[
                    &delete_item(host, first, true),
                    &delete_item(host, second, true),
                ]),
            );
            let summary = summary_of(&response, 1);
            assert_eq!(summary["groups"], 1, "the true count for the second");
            assert_eq!(group_numbers(host, group), vec![3], "both removals hold");
            assert!(point_number_of(host.document(), first).is_none());
            assert!(point_number_of(host.document(), second).is_none());
        });
    }

    /// A renumber that would leave a group without members is refused: the
    /// host's point write re-resolves the groups' member lists, so the old
    /// number leaves a group that holds only the point — the same rule the
    /// member-list writes and the cascade follow.
    #[test]
    fn a_renumber_that_would_empty_a_group_is_refused() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let _other = create_point(host, Some(2));
            let alone = create_group(host, "Alone", &[1]);
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, point, &[set("/civil/number", "9")]),
                    &update_item(host, alone, &[set("/civil/description", r#""x""#)]),
                ]),
            );
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "GroupWouldEmpty");
            assert_eq!(errors[0].path, "/civil/number");
            assert!(
                errors[0].message.contains("Alone") && errors[0].message.contains("re-resolves"),
                "{}",
                errors[0].message
            );
            assert_eq!(rejection_of(&response, 1).0, "RequestNotApplied");
            assert_eq!(response.undo_step, None);
            assert_eq!(group_numbers(host, alone), vec![1], "nothing applied");
            let points = document::classes::civil::cogo_points(host.document());
            assert!(points.iter().any(|p| p.number == 1), "the point stays");
        });
    }

    /// A group item that writes no member list inherits the one the
    /// earlier items leave: the number the renumber took away is dropped,
    /// the way the setter's own resolution drops it, so the write
    /// validated is the write applied.
    #[test]
    fn a_group_item_inherits_the_list_the_earlier_items_leave() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let _other = create_point(host, Some(2));
            let group = create_group(host, "G", &[1, 2]);
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, point, &[set("/civil/number", "9")]),
                    &update_item(host, group, &[set("/civil/description", r#""left""#)]),
                ]),
            );
            assert!(
                response.undo_step.is_some(),
                "both items apply: {:?}",
                rejection_of(&response, 1)
            );
            assert_eq!(
                group_numbers(host, group),
                vec![2],
                "the dead number is gone"
            );
            let points = document::classes::civil::cogo_points(host.document());
            assert!(points.iter().any(|p| p.number == 9), "the renumber holds");
        });
    }

    /// Two items cannot set the same group: the later item is refused with
    /// the duplicate reason, the earlier one with the all-or-nothing note.
    #[test]
    fn two_items_cannot_set_the_same_group() {
        with_capable_caller(|host| {
            create_point(host, Some(1));
            let group = create_group(host, "G", &[1]);
            let response = run_update(
                host,
                &update_request(&[
                    &update_item(host, group, &[set("/civil/description", r#""a""#)]),
                    &update_item(host, group, &[set("/civil/description", r#""b""#)]),
                ]),
            );
            assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "DuplicateInRequest");
            assert_eq!(errors[0].path, "/ref");
            assert_eq!(response.undo_step, None);
        });
    }

    // ------------------------------------------------------- the deletes

    #[test]
    fn a_point_no_group_lists_is_deleted_and_answered() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(7));
            let revision_before = host.revision();
            let response = run_delete(host, &delete_request(&[&delete_item(host, point, false)]));
            let summary = summary_of(&response, 0);
            assert_eq!(summary["ref"], format!("{:X}", point.value()));
            assert_eq!(summary["kind"], "cogo_point");
            assert_eq!(summary["number"], 7);
            assert_eq!(summary["groups"], 0);
            assert_eq!(summary["removed_from_groups"], serde_json::json!([]));
            assert_eq!(summary["rev"], host.revision());
            assert!(host.revision() > revision_before, "the drawing moved");
            let step = response.undo_step.as_ref().expect("one undo step");
            assert_eq!(step.label, "Plugin delete");
            assert!(
                point_number_of(host.document(), point).is_none(),
                "the point is gone"
            );
            assert!(
                document::classes::civil::cogo_points(host.document())
                    .iter()
                    .all(|p| p.number != 7),
                "the database row is gone"
            );
        });
    }

    #[test]
    fn a_delete_is_refused_while_a_group_lists_the_point() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let number = point_number_of(host.document(), point).unwrap();
            create_group(host, "Listed", &[number]);
            create_group(host, "Second", &[number]);
            let revision = host.revision();
            let response = run_delete(host, &delete_request(&[&delete_item(host, point, false)]));
            let (code, message, errors) = rejection_of(&response, 0);
            assert_eq!(code, "HasDependents");
            assert!(message.contains("2 point group(s)"), "{message}");
            assert!(message.contains("\"Listed\""), "{message}");
            assert!(message.contains("\"Second\""), "{message}");
            assert!(message.contains("cascade:true"), "{message}");
            assert_eq!(errors.len(), 2, "one field error per listing group");
            assert!(errors.iter().all(|error| error.code == "ListGroup"));
            let named = errors
                .iter()
                .map(|error| error.message.clone())
                .collect::<Vec<_>>()
                .join("; ");
            assert!(named.contains("Listed"), "{named}");
            assert!(named.contains("Second"), "{named}");
            assert_eq!(response.undo_step, None);
            assert_eq!(host.revision(), revision, "nothing was removed");
            assert!(point_number_of(host.document(), point).is_some());
        });
    }

    #[test]
    fn the_cascade_removes_the_point_from_the_listing_groups() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let number = point_number_of(host.document(), point).unwrap();
            let other_point = create_point(host, Some(2));
            let other = point_number_of(host.document(), other_point).unwrap();
            let listed = create_group(host, "Listed", &[number, other]);
            let second = create_group(host, "Second", &[number, other]);
            let keeper = create_group(host, "Keeper", &[other]);
            let response = run_delete(host, &delete_request(&[&delete_item(host, point, true)]));
            let summary = summary_of(&response, 0);
            assert_eq!(summary["groups"], 2, "the true count");
            let removed: Vec<String> = summary["removed_from_groups"]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| h.as_str().unwrap().to_owned())
                .collect();
            assert!(removed.contains(&format!("{:X}", listed.value())));
            assert!(removed.contains(&format!("{:X}", second.value())));
            assert_eq!(summary["groups_truncated"], false);
            assert!(response.undo_step.is_some());
            assert!(
                point_number_of(host.document(), point).is_none(),
                "the point is gone"
            );
            // The listing groups hold their members without the point; the
            // group that never listed it keeps its member.
            assert_eq!(group_numbers(host, listed), vec![other]);
            assert_eq!(group_numbers(host, second), vec![other]);
            assert_eq!(group_numbers(host, keeper), vec![other]);
        });
    }

    #[test]
    fn a_cascade_that_would_empty_a_group_is_refused_per_item() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let number = point_number_of(host.document(), point).unwrap();
            create_group(host, "Only", &[number]);
            let revision = host.revision();
            let response = run_delete(host, &delete_request(&[&delete_item(host, point, true)]));
            let (code, message, errors) = rejection_of(&response, 0);
            assert_eq!(code, "CascadeFailed");
            assert!(message.contains("Only"), "{message}");
            assert!(message.contains("empty"), "{message}");
            assert_eq!(errors[0].code, "GroupWouldEmpty");
            assert_eq!(response.undo_step, None);
            assert_eq!(host.revision(), revision);
            assert!(point_number_of(host.document(), point).is_some());
        });
    }

    /// A group carrying a lock rides the cascade: the host's setter
    /// rewrites its member list (the settings its rewrite form keeps are
    /// the group's own affair), and the point is removed in the same undo
    /// step.
    #[test]
    fn the_cascade_rewrites_a_group_that_carries_a_lock() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let number = point_number_of(host.document(), point).unwrap();
            let keeper_point = create_point(host, Some(2));
            let keeper = point_number_of(host.document(), keeper_point).unwrap();
            let group = create_group(host, "Locked", &[number, keeper]);
            document::classes::civil::set_point_group_overrides(
                host.document_mut(),
                group,
                &document::classes::civil::PointGroupOverrides {
                    point_style: None,
                    label_style: None,
                    elevation: None,
                    raw_description: None,
                    locked: true,
                    classification: document::classes::civil::PointGroupClassification::None,
                },
            )
            .expect("the lock is written");
            let response = run_delete(host, &delete_request(&[&delete_item(host, point, true)]));
            let summary = summary_of(&response, 0);
            assert_eq!(summary["groups"], 1);
            assert!(
                response.undo_step.is_some(),
                "one undo step for the whole request"
            );
            assert!(
                point_number_of(host.document(), point).is_none(),
                "the point is gone"
            );
            assert_eq!(
                group_numbers(host, group),
                vec![keeper],
                "the list lost the point"
            );
        });
    }

    // ------------------------------------------------ the request shapes

    /// Moving and naming many points writes the point database once per
    /// request, not once per point: 2,000 points in requests of 128 (two
    /// writes each, under the write cap) stay quick, and every point gets
    /// its own position and name.
    #[test]
    fn two_thousand_points_are_moved_and_named_in_one_pass_per_request() {
        with_capable_caller(|host| {
            let mut handles = Vec::new();
            for batch in 0..8u32 {
                let items: Vec<String> = (0..250u32)
                    .map(|i| {
                        let n = batch * 250 + i;
                        format!(r#"{{"kind":"cogo_point","params":{{"/civil/position":[{},6900000,10]}}}}"#, 500000 + n)
                    })
                    .collect();
                let mut context = context(host);
                let response = crate::plugin::writes::entity_create(
                    &mut context,
                    &OpRequest {
                        request_id: 93,
                        op_id: ops::OP_CREATE.to_owned(),
                        undo: Some(OpUndo { label: "test points".to_owned(), mode: OpUndoMode::Auto }),
                        apply: OpApply::AllOrNothing,
                        items: items
                            .iter()
                            .enumerate()
                            .map(|(at, args)| OpItem { item_id: at as u32, args_json: args.clone() })
                            .collect(),
                    },
                )
                .expect("the create serves the request");
                for at in 0..items.len() {
                    let summary = summary_of(&response, at);
                    handles.push(document::Handle::new(
                        u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
                    ));
                }
            }
            let started = std::time::Instant::now();
            for chunk in handles.chunks(128) {
                let items: Vec<String> = chunk
                    .iter()
                    .map(|handle| {
                        let n = handle.value();
                        update_item(
                            host,
                            *handle,
                            &[
                                set("/civil/position", &format!("[{},6900100,{}]", 500000 + n, 20 + n % 7)),
                                set("/civil/name", &format!(r#""M{n}""#)),
                            ],
                        )
                    })
                    .collect();
                let refs: Vec<&str> = items.iter().map(String::as_str).collect();
                let response = run_update(host, &update_request(&refs));
                assert!(response.undo_step.is_some(), "one undo step per request");
                for at in 0..refs.len() {
                    summary_of(&response, at);
                }
            }
            let took = started.elapsed();
            eprintln!("2,000 points moved and named in 16 requests: {} ms", took.as_millis());
            let points = document::classes::civil::cogo_points(host.document());
            assert_eq!(points.len(), 2000);
            for (at, handle) in handles.iter().enumerate() {
                let n = handle.value();
                let point = &points[at];
                assert_eq!(point.number, at as u32 + 1);
                assert_eq!(point.position.x, (500000 + n) as f64);
                assert_eq!(point.position.y, 6900100.0);
                assert_eq!(point.position.z, (20 + n % 7) as f64);
                assert_eq!(point.name.as_deref(), Some(format!("M{n}").as_str()));
            }
            // Written once per point this took 36 s in a test build; once
            // per request, about 2.5 s.
            assert!(
                took < std::time::Duration::from_secs(8),
                "moving and naming 2,000 points took {} ms: the point database is written once per point",
                took.as_millis()
            );
        });
    }

    #[test]
    fn the_total_write_cap_is_refused_per_request() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let write = r#"{"op":"set","path":"/civil/description","value":"x"}"#;
            let writes = std::iter::repeat_n(write, MAX_UPDATE_WRITES + 1)
                .collect::<Vec<_>>()
                .join(",");
            let response = run_update(
                host,
                &update_request(&[&format!(
                    r#"{{"ref":"{:X}","expected_rev":{},"writes":[{writes}]}}"#,
                    point.value(),
                    host.revision(),
                )]),
            );
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "TooManyWrites");
            assert!(
                message.contains(&MAX_UPDATE_WRITES.to_string()),
                "{message}"
            );
            assert_eq!(response.undo_step, None);
        });
    }

    #[test]
    fn a_malformed_item_names_the_parse_problem() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let response = run_update(
                host,
                &update_request(&[
                    // Unexpected end: the object never closes.
                    &format!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set""#,
                        point.value(),
                        host.revision()
                    ),
                    // Valid JSON, but an array, not an object.
                    r#"["ref"]"#,
                ]),
            );
            let (code, first, _) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidRequest");
            assert!(first.contains("not valid JSON"), "{first}");
            let (code, second, _) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidRequest");
            assert!(second.contains("not an object"), "{second}");
            assert_eq!(response.undo_step, None);
        });
    }

    /// Multi-byte text is safe where the op answers it back: an undo label
    /// with `é`, `€` and an emoji rides the answer whole, and an unknown
    /// key with the same characters comes back as a field error naming the
    /// key — never a sliced character.
    #[test]
    fn a_multi_byte_label_and_an_unknown_key_are_answered_whole() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let mut request = update_request(&[&format!(
                concat!(
                    r#"{{"ref":"{:X}","expected_rev":{},"schlüssel €":"x","writes":[{{"op":"set","#,
                    r#""pat"#,
                    r#"":"/civil/description","value":"déjà vu 🚀"}}]}}"#
                ),
                point.value(),
                host.revision()
            )]);
            request.undo.as_mut().unwrap().label = "Ändern é € 🚀".to_owned();
            let response = run_update(host, &request);
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidRequest");
            assert_eq!(errors[0].path, "/schlüssel €");
            assert_eq!(response.undo_step, None);
            // The label rides a successful request whole.
            let mut made = update_request(&[&update_item(
                host,
                point,
                &[set("/civil/description", r#""déjà vu 🚀""#)],
            )]);
            made.undo.as_mut().unwrap().label = "Ändern é € 🚀".to_owned();
            let response = run_update(host, &made);
            assert_eq!(
                response.undo_step.as_ref().map(|step| step.label.as_str()),
                Some("Ändern é € 🚀")
            );
            let points = document::classes::civil::cogo_points(host.document());
            assert_eq!(
                points
                    .iter()
                    .find(|p| p.number == 1)
                    .unwrap()
                    .description
                    .as_deref(),
                Some("déjà vu 🚀")
            );
        });
    }

    // ------------------------------------------------------------ joining

    /// Several requests that join the plugin's open group land exactly one
    /// step when the plugin ends the group; the answers name the group's
    /// step; a refusal in one of them leaves the others applied; a request
    /// whose writes carry only the values the objects already hold reports
    /// no step.
    #[test]
    fn joined_requests_land_one_step_when_the_group_closes() {
        with_capable_caller(|host| {
            let first = create_point(host, Some(1));
            let second = create_point(host, Some(2));
            let steps_open = host.undo_stack_len();
            host.begin_undo_group("Grouped change");
            let batches: [Vec<String>; 4] = [
                vec![update_item(host, first, &[set("/civil/description", r#""één""#)])],
                // A refusal inside the gesture: the request is
                // all-or-nothing, so nothing of it applies, and the
                // gesture's other requests stay applied.
                vec![update_item(host, second, &[set("/civil/number", "0")])],
                // Another applied request after the refused one.
                vec![update_item(host, second, &[set("/civil/description", r#""twee""#)])],
                // A request whose write carries the stored value reports
                // no step, for nothing of it changed the drawing.
                vec![update_item(host, first, &[set("/civil/description", r#""één""#)])],
            ];
            let responses: Vec<OpResponse> = batches
                .iter()
                .map(|items| {
                    let items: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
                    run_update(host, &joined_update(&items))
                })
                .collect();
            // Every applied request names the group's step; the voided one
            // names none. The last request's write carries the value the
            // point already holds, but the host's writer replaces the
            // point's image all the same — the history's criterion — so it
            // names the step too, and the step lands.
            let ids: Vec<Option<(u64, String)>> = responses
                .iter()
                .map(|response| {
                    response
                        .undo_step
                        .as_ref()
                        .map(|step| (step.step_id, step.label.clone()))
                })
                .collect();
            let first_id = ids[0].clone().unwrap_or((0, String::new())).0;
            assert_eq!(
                ids[0].as_ref().map(|(_, label)| label.as_str()),
                Some("Grouped change")
            );
            assert_eq!(ids[1], None, "the voided request reports no step");
            assert_eq!(ids[2], ids[0], "the third request names the group's step");
            assert_eq!(ids[3], ids[0], "the equal-value write still lands");
            assert_ne!(first_id, 0, "the group's step carries a counter id");
            // The refused item of the second request.
            assert_eq!(rejection_of(&responses[1], 0).0, "InvalidParams");
            assert_eq!(
                host.undo_stack_len(),
                steps_open,
                "no step lands while the group is held"
            );
            host.end_undo_group();
            assert_eq!(
                host.undo_stack_len(),
                steps_open + 1,
                "the gesture lands exactly one step"
            );
            let points = document::classes::civil::cogo_points(host.document());
            assert_eq!(
                points.iter().find(|p| p.number == 1).unwrap().description.as_deref(),
                Some("één")
            );
            assert_eq!(
                points.iter().find(|p| p.number == 2).unwrap().description.as_deref(),
                Some("twee")
            );
        });
    }

    /// The step report of a joined request follows the history's own
    /// comparison: a write the host re-resolves to the values the group
    /// already carries (a list with a repeated member for the stored one)
    /// reports no step and the group lands none; a request whose values
    /// equal what the objects carry after an earlier item of the gesture
    /// rewrote them names the gesture's step, which lands.
    #[test]
    fn the_joined_step_report_agrees_with_the_landed_step() {
        with_capable_caller(|host| {
            create_point(host, Some(5));
            let group = create_group(host, "Members", &[5]);
            host.begin_undo_group("Reorder gesture");
            let steps_open = host.undo_stack_len();
            // The repeated member is resolved away: no step either way.
            let mut request = joined_update(&[&update_item(
                host,
                group,
                &[set("/civil/point_numbers", "[5,5]")],
            )]);
            request.apply = OpApply::BestEffort;
            let response = run_update(host, &request);
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert_eq!(
                response.undo_step, None,
                "the write the host resolves away reports no step"
            );
            host.end_undo_group();
            assert_eq!(
                host.undo_stack_len(),
                steps_open,
                "the group landed no step for it"
            );
        });
        with_capable_caller(|host| {
            let gone = create_point(host, Some(8));
            create_point(host, Some(7));
            let group = create_group(host, "Members", &[7, 8]);
            host.begin_undo_group("Rewrite gesture");
            // The first request removes point 8 and rewrites the group to
            // [7] (the cascade); the second writes [7] — equal to what the
            // group carries now.
            let mut first_request = delete_request(&[&delete_item(host, gone, true)]);
            first_request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let mut context = context(host);
            let first = entity_delete(&mut context, &first_request)
                .expect("the delete serves the request");
            assert!(
                matches!(
                    &first.results[0].outcome,
                    OpItemOutcome::Applied { .. }
                ),
                "the removal applies: {:?}",
                first.results[0].outcome
            );
            assert!(first.undo_step.is_some(), "the gesture's step is named");
            let second = run_update(
                host,
                &joined_update(&[&update_item(
                    host,
                    group,
                    &[set("/civil/point_numbers", "[7]")],
                )]),
            );
            assert!(matches!(
                &second.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert_eq!(
                second.undo_step, first.undo_step,
                "the equal-value write names the gesture's step"
            );
            let steps_open = host.undo_stack_len();
            host.end_undo_group();
            assert_eq!(
                host.undo_stack_len(),
                steps_open + 1,
                "exactly one step lands for the gesture"
            );
        });
    }

    /// A member list that only reorders (or repeats) the set the group
    /// already carries is a no-op write, like the point's own number: the
    /// item applies and reports no step of its own, best-effort or joined —
    /// and a joined request gives the open group no step it would not land
    /// otherwise.
    #[test]
    fn a_reordered_member_list_changes_nothing_and_lands_no_step() {
        with_capable_caller(|host| {
            let _first = create_point(host, Some(1));
            let _second = create_point(host, Some(2));
            let group = create_group(host, "Set", &[1, 2]);
            // An own request: applied, no step reported, none landed.
            let steps = host.undo_stack_len();
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    group,
                    &[set("/civil/point_numbers", "[2,1]")],
                )]),
            );
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert_eq!(
                response.undo_step, None,
                "the reorder lands no step of its own"
            );
            assert_eq!(host.undo_stack_len(), steps, "and none landed");
            assert_eq!(group_numbers(host, group), vec![1, 2]);
            // Best-effort: the same.
            let response = run_update(
                host,
                &best_effort_update(&[&update_item(
                    host,
                    group,
                    &[set("/civil/point_numbers", "[2,1]")],
                )]),
            );
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert_eq!(response.undo_step, None, "no step best-effort either");
            assert_eq!(host.undo_stack_len(), steps);
            // Joined: the open group is given no step it would not land.
            host.begin_undo_group("Reorder gesture");
            let steps_open = host.undo_stack_len();
            let mut request = joined_update(&[&update_item(
                host,
                group,
                &[set("/civil/point_numbers", "[2,1]")],
            )]);
            request.apply = OpApply::BestEffort;
            let response = run_update(host, &request);
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert_eq!(response.undo_step, None, "the joined reorder names no step");
            host.end_undo_group();
            assert_eq!(
                host.undo_stack_len(),
                steps_open,
                "the group landed no step for it"
            );
        });
    }

    /// A drawing whose point-group node object is gone — the roots name
    /// it, the object is not there — refuses every point and group item at
    /// validation (create, change and delete alike), with the missing
    /// support named, nothing applied, no step, and nothing of a joined
    /// request in the open group. A surface item needs no point support
    /// and still applies.
    #[test]
    fn a_drawing_without_the_point_group_node_is_refused_at_validation() {
        with_capable_caller(|host| {
            let point = create_point(host, Some(1));
            let group = create_group(host, "Kept", &[1]);
            let node = host
                .document()
                .objects
                .values()
                .find_map(|object| match object {
                    document::objects::ObjectType::Civil(record)
                        if record.dxf_name == "AECC_POINT_GROUP_NODE" =>
                    {
                        Some(record.handle)
                    }
                    _ => None,
                })
                .expect("the drawing's point-group node");
            host.document_mut().objects.remove(&node);
            let revision = host.revision();
            // The change.
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    point,
                    &[set("/civil/description", r#""x""#)],
                )]),
            );
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "PointSupportMissing", "{message}");
            assert!(message.contains("_All Points"), "{message}");
            assert_eq!(response.undo_step, None, "no step for the refused request");
            // The removal.
            let response = run_delete(host, &delete_request(&[&delete_item(host, point, false)]));
            assert_eq!(rejection_of(&response, 0).0, "PointSupportMissing");
            // The creation.
            let response = create_response(
                host,
                r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#,
            );
            assert_eq!(rejection_of(&response, 0).0, "PointSupportMissing");
            // The group item the same way.
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    group,
                    &[set("/civil/description", r#""y""#)],
                )]),
            );
            assert_eq!(rejection_of(&response, 0).0, "PointSupportMissing");
            assert_eq!(host.revision(), revision, "nothing was applied");
            // A surface item does not need the point support.
            let response = create_response(
                host,
                r#"{"kind":"tin_surface","params":{"/civil/name":"Unsupported"}}"#,
            );
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            // A joined request leaves nothing of itself in the open group.
            host.begin_undo_group("Broken gesture");
            let steps_open = host.undo_stack_len();
            let mut request = joined_update(&[&update_item(
                host,
                point,
                &[set("/civil/description", r#""x""#)],
            )]);
            request.apply = OpApply::BestEffort;
            let response = run_update(host, &request);
            assert_eq!(rejection_of(&response, 0).0, "PointSupportMissing");
            assert_eq!(response.undo_step, None, "the group is given no step");
            host.end_undo_group();
            assert_eq!(
                host.undo_stack_len(),
                steps_open,
                "no step lands for the joined request"
            );
            // The drawing still carries the point and the group.
            assert_eq!(point_number_of(host.document(), point), Some(1));
            assert_eq!(group_numbers(host, group), vec![1]);
        });
    }

    /// A point group the host's setter refuses is refused per item at
    /// validation: one that carries overrides, and one whose record the
    /// drawing's point-group node does not list.
    #[test]
    fn groups_the_setter_refuses_are_refused_at_validation() {
        with_capable_caller(|host| {
            create_point(host, Some(1));
            let group = create_group(host, "Plain", &[1]);
            // The group a node does not list: the same record under a fresh
            // handle — record-level visible, not a member of the node.
            let record = group_record(host.document(), group)
                .expect("the group's record")
                .clone();
            let twin_handle = document::Handle::new(0x7F01);
            host.document_mut()
                .objects
                .insert(twin_handle, document::objects::ObjectType::Civil(record));
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    twin_handle,
                    &[set("/civil/description", r#""x""#)],
                )]),
            );
            let (code, message, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams", "{message}");
            assert_eq!(errors[0].code, "GroupUnregistered", "{message}");
            // The group that carries overrides.
            let overrides = document::classes::civil::PointGroupOverrides {
                locked: true,
                point_style: None,
                label_style: None,
                elevation: None,
                raw_description: None,
                classification: document::classes::civil::PointGroupClassification::None,
            };
            document::classes::civil::set_point_group_overrides(
                host.document_mut(),
                group,
                &overrides,
            )
            .expect("the overrides are set");
            let response = run_update(
                host,
                &update_request(&[&update_item(
                    host,
                    group,
                    &[set("/civil/description", r#""x""#)],
                )]),
            );
            let (code, message, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams", "{message}");
            assert_eq!(errors[0].code, "GroupOverrides", "{message}");
            // The reason says what would happen: the host's setter would
            // drop the overrides, so the group cannot be changed through
            // this API in this version.
            assert!(errors[0].message.contains("drop"), "{}", errors[0].message);
            assert!(
                errors[0].message.contains("cannot be changed"),
                "{}",
                errors[0].message
            );
            assert!(
                errors[0].message.contains("in this version"),
                "{}",
                errors[0].message
            );
            assert_eq!(response.undo_step, None);
        });
    }

    /// A best-effort request may join the open group: applied items land in
    /// the group's step, refused items carry their reasons, and the group's
    /// step lands once when the plugin ends the group.
    #[test]
    fn a_best_effort_request_joins_the_open_group() {
        with_capable_caller(|host| {
            let first = create_point(host, Some(1));
            let second = create_point(host, Some(2));
            host.begin_undo_group("Bulk edit");
            let steps_open = host.undo_stack_len();
            let mut request = best_effort_update(&[
                &update_item(host, first, &[set("/civil/description", r#""held""#)]),
                &update_item(host, second, &[set("/civil/position", "[1,2,3]")]),
                &update_item(host, first, &[set("/civil/number", "0")]),
            ]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = run_update(host, &request);
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert!(matches!(
                &response.results[1].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert_eq!(rejection_of(&response, 2).0, "InvalidParams");
            let step = response.undo_step.as_ref().expect("the group's step");
            assert_eq!(step.label, "Bulk edit");
            assert_eq!(host.undo_stack_len(), steps_open);
            host.end_undo_group();
            assert_eq!(
                host.undo_stack_len(),
                steps_open + 1,
                "exactly one step for the joined best-effort request"
            );
            let points = document::classes::civil::cogo_points(host.document());
            let moved = points.iter().find(|p| p.number == 2).unwrap();
            assert_eq!(
                (moved.position.x, moved.position.y, moved.position.z),
                (1.0, 2.0, 3.0)
            );
        });
    }
}
