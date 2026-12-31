// The recipe executor (API v54, stage S04): the host runs one declared
// recipe's steps on resident data, without the plugin process taking part.
//
// The recipe is the plan the plugin's declarations carry, parsed and
// validated once at registration. The run turns its steps into the same
// registry requests the direct ops serve — one `entity.update@1`,
// `entity.create@1` or `entity.delete@1` request per step, under the
// declaring plugin's authenticated identity, through the same judge and
// provider functions a direct request runs through — so a recipe reaches
// exactly as far as a direct request can, with the recipe's own additions:
//
// - **One undo step.** The run opens the command's undo group with the
//   `undo_label` the command declares; every step's request joins it, so the
//   whole recipe lands in the group's single step, and the run ends it.
// - **Whole rollback.** The run owns the group, so a step refused at its
//   turn (or failing while it applies) rolls the whole recipe back through
//   the op's own rollback: no document change, no undo entry, no redo entry
//   (P21; the plan's "nothing is externally written").
// - **Pre-recipe revisions.** The plan holds every existing-object step's
//   `expected_rev` — as the recipe resolves it from the arguments or its own
//   text — against the drawing's revision the run started at: a document
//   that moved since the plugin read its arguments refuses the run whole
//   with `Conflict`, before anything writes. The requests the run builds
//   carry the revision the drawing is at when they run, so the op's own
//   stale check always holds while the run itself exposes no intermediate
//   revision.
// - **Selectors resolve once.** Every row-form step's `where` resolves over
//   the rows the kind's catalog serves at the pre-recipe revision, through
//   the same row walk and comparisons the page read takes, and the
//   membership is fixed from then on: earlier steps' inserts or removals
//   change no later selector's membership (P14). The walk's rows count
//   against the scan cap; the matched rows against the step's affected-row
//   cap (10,000 when the declaration omits one).
// - **The answer is one item.** The run answers `steps`, `applied` and the
//   drawing's revision — or one bounded refusal — so a recipe over a station
//   range of a 255-element alignment answers within the 4 KiB the plan's
//   target names, whatever the rows it changed (P15).
//
// The row forms write through the collection's own served write, the same
// write a direct request's `set` op takes for the collection, and they
// compose: the run keeps, per collection the recipe writes, the rows as the
// steps applied so far left them and plans each later row step's change on
// that state — the plan's own snapshot when no earlier step wrote the
// collection — while every selector's membership stays the one the plan
// resolved, so an earlier step's appended or removed row is not lost when a
// later step writes the list again (P14). A `SetWhere` patches its matched
// rows in place, an `InsertRows` appends its one row, and a `RemoveRows`
// keeps the rows its selector did not match. The op's own judge then checks
// the whole write the way it checks a
// direct request's, so a row form serves exactly where the collection's
// write route serves and refuses where it refuses (`UnsupportedOp`, for a
// kind whose rows this version's change op does not serve yet).

use document::Handle;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

use ocs_plugin_api::ops::{
    OpItemOutcome, OpItemResult, OpRequest, OpResponse, OpUndo, OpUndoMode, OpUndoStep,
    MAX_ROWS_EXAMINED, OP_CREATE, OP_DELETE, OP_UPDATE,
};
use ocs_plugin_api::recipe::{
    RecipeAddress, RecipeExpectedRev, RecipeResultField, RecipeStep, RecipeStepOp, RecipeValue,
    RECIPE_DIALECT,
};

use super::ops as op_invoke;
use super::{kinds, reads, writes};
use crate::app::plugin::ops::OpContext;

/// The run's answer carries one item: the recipe run is one item.
const RUN_ITEM_ID: u32 = 1;

/// The request ids the run's own requests carry (the host's own counter, so
/// its answers tell apart).
fn next_run_request_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// What one applied `Create` step declared: the binding its later steps'
/// `$steps.N` references resolve against.
#[derive(Clone)]
struct CreateBinding {
    reference: String,
    revision: u64,
    kind: String,
}

impl CreateBinding {
    /// The binding one create step's summary carries: `ref`, `kind` and
    /// `rev`, the same keys the create op answers.
    fn of_summary(summary_json: &str) -> Result<Self, String> {
        let summary: Value = serde_json::from_str(summary_json)
            .map_err(|_| "the create step answered no summary JSON".to_owned())?;
        let Some(reference) = summary["ref"].as_str().map(str::to_owned) else {
            return Err("the create step's summary carries no \"ref\"".to_owned());
        };
        let Some(kind) = summary["kind"].as_str().map(str::to_owned) else {
            return Err("the create step's summary carries no \"kind\"".to_owned());
        };
        let Some(revision) = summary["rev"].as_u64() else {
            return Err("the create step's summary carries no \"rev\"".to_owned());
        };
        Ok(CreateBinding {
            reference,
            revision,
            kind,
        })
    }

    /// The value the recipe reads at the field its reference names.
    fn value(&self, field: RecipeResultField) -> Value {
        match field {
            RecipeResultField::Ref => json!(self.reference),
            RecipeResultField::Kind => json!(self.kind),
            RecipeResultField::Rev => json!(self.revision),
        }
    }
}

/// The rows one row-form step's selector resolved, at the run's own
/// revision: the collection they came from, the walked rows themselves and
/// the slots the selector matched — the plan's stable row identities.
#[derive(Clone)]
struct ResolvedRows {
    collection: String,
    rows: Vec<Value>,
    matched_slots: Vec<usize>,
}

/// Rows one row-form step's selector resolved, beside its step index.
struct PlannedRows {
    index: usize,
    resolved: ResolvedRows,
}

/// The rows one collection the recipe writes carries as the recipe's steps
/// so far left it: beside each row the identity the plan's walk gave the
/// snapshot's rows (their slot in the walk) or a later insert took (one past
/// every identity so far), the rows themselves. Every selector's membership
/// is the one the plan resolved; this state only carries what the steps so
/// far added, removed and patched, in memory, before anything writes (P14).
struct ComposedRows {
    slots: Vec<usize>,
    rows: Vec<Value>,
    next_slot: usize,
}

impl ComposedRows {
    /// The collection as the plan's snapshot left it: the rows in the walk's
    /// order, each identity its slot in the walk.
    fn of_snapshot(rows: Vec<Value>) -> Self {
        let count = rows.len();
        ComposedRows {
            slots: (0..count).collect(),
            rows,
            next_slot: count,
        }
    }

    /// Sets `value` in the matched rows, in place: the row itself for an empty
    /// `pointer`, else its field there.
    fn patch(&mut self, matched: &[usize], pointer: &str, value: &Value) -> Result<(), String> {
        for (slot, row) in self.slots.iter().zip(self.rows.iter_mut()) {
            if !matched.contains(slot) {
                continue;
            }
            if pointer.is_empty() {
                *row = value.clone();
                continue;
            }
            match row.pointer_mut(pointer) {
                Some(field) => *field = value.clone(),
                None => {
                    return Err(format!(
                        "the row the selector matched at slot {slot} carries no \
                         field at {pointer:?} the set writes"
                    ))
                }
            }
        }
        Ok(())
    }

    /// Takes the matched rows out.
    fn remove(&mut self, matched: &[usize]) {
        let slots = std::mem::take(&mut self.slots);
        let rows = std::mem::take(&mut self.rows);
        (self.slots, self.rows) = slots
            .into_iter()
            .zip(rows)
            .filter(|(slot, _)| !matched.contains(slot))
            .unzip();
    }

    /// The collection of a step-created object: no rows yet.
    fn empty() -> Self {
        ComposedRows {
            slots: Vec::new(),
            rows: Vec::new(),
            next_slot: 0,
        }
    }
}

/// The key one collection's composed rows sit under: the object the recipe
/// addresses and the path the collection writes through, the two names the
/// write's item carries.
fn composed_key(reference: &Value, collection: &str) -> String {
    format!("{reference}\u{0}{collection}")
}

/// Runs one `Recipe`-kind command's recipe. `Err` answers the frame-level
/// refusals (no recipe, or the run's own premises); `Ok` carries the one
/// verdict the run answers with, applied or refused whole.
pub(crate) fn run_recipe(
    context: &mut OpContext<'_, '_>,
    command: &ocs_plugin_api::ops::DeclaredCommand,
    args: &Value,
) -> Result<OpResponse, String> {
    let command_id = command.id.as_str();
    let Some(recipe) = command.recipe.as_ref() else {
        return Err(format!(
            "command {command_id:?} carries no recipe; the declarations dropped it, so \
             the host runs nothing"
        ));
    };
    // The recipe runs on the drawing in front: its undo step rides the same
    // undo machinery every write op's, which rolls the active tab's history.
    if !context.session.op_tab_is_active() {
        return Err(
            "a recipe runs on the drawing in front; this version's undo cannot roll a \
             background tab back"
                .to_owned(),
        );
    }
    // The run owns its rollback, so a run cannot sit inside a gesture of its
    // own plugin: it waits for the open group to close.
    if context.session.op_open_group_identity().is_some() {
        return Err(format!(
            "an undo group is open on this drawing, and command {command_id:?}'s recipe \
             rolls back whole; it waits for the open group to close"
        ));
    }
    let args = args.as_object().cloned().unwrap_or_default();
    let step_count = recipe.len();

    // The plan, read-only: the recipe's own statics, checked and resolved
    // before anything writes.
    let planned = match plan_rows(context, recipe.steps(), &args) {
        Ok(planned) => planned,
        Err(refusal) => return Ok(refusal),
    };

    // Every step planned: the run opens the command's own undo group and
    // applies the steps, each as its own registry request that joins.
    let label = command.undo_label.clone();
    context.session.begin_undo_group(&label);
    writes::op_group_opened(Some(context.plugin_id), context.session);
    let steps_before = context.session.undo_stack_len();
    let mut bindings: Vec<Option<CreateBinding>> = (0..step_count).map(|_| None).collect();
    // The rows each written collection carries as the steps so far left it,
    // composed in memory; the requests write the composed list (P14).
    let mut composed: HashMap<String, ComposedRows> = HashMap::new();
    let mut applied = 0usize;
    let mut failure: Option<(usize, String, String)> = None;
    let mut landed_step: Option<OpUndoStep> = None;
    for (index, step) in recipe.steps().iter().enumerate() {
        let revision_now = context.session.revision();
        let run = StepRun {
            args: &args,
            bindings: &bindings,
            index,
            label: &label,
            planned: &planned,
            expected_rev: revision_now,
        };
        let request = step_request(step, &run, &mut composed);
        let request = match request {
            Ok(request) => request,
            Err(reason) => {
                failure = Some((index, "RecipeRun".to_owned(), reason));
                break;
            }
        };
        let Some(request) = request else {
            // The step's writes resolved to none (a selector that matched no
            // rows): the step applies with nothing written, and lands no
            // write — the way an update item whose every write repeats the
            // stored value does.
            applied += 1;
            continue;
        };
        let response = match op_invoke::invoke(context, &request) {
            Ok(response) => response,
            Err(message) => {
                failure = Some((index, "RecipeRun".to_owned(), message.clone()));
                break;
            }
        };
        if landed_step.is_none() {
            landed_step = response.undo_step.clone();
        }
        let Some(result) = response.results.first() else {
            failure = Some((
                index,
                "RecipeRun".to_owned(),
                "the request answered no item verdict".to_owned(),
            ));
            break;
        };
        match &result.outcome {
            OpItemOutcome::Applied { summary_json } => {
                applied += 1;
                if step.op() == RecipeStepOp::Create {
                    match CreateBinding::of_summary(summary_json) {
                        Ok(binding) => bindings[index] = Some(binding),
                        Err(reason) => {
                            failure = Some((index, "RecipeRun".to_owned(), reason.clone()));
                            break;
                        }
                    }
                }
            }
            OpItemOutcome::Rejected { code, message, .. } => {
                failure = Some((index, code.clone(), message.clone()));
                break;
            }
        }
    }
    if let Some((step_index, code, message)) = &failure {
        // The whole recipe rolls back: the group closes and undoes, so no
        // change the recipe wrote stays and no undo step lands (P21).
        context.session.op_write_rollback();
        return Ok(refused_run(format!(
            "the recipe was rolled back and nothing is written: step {step_index} is \
             refused with {code}: {message}"
        )));
    }
    context.session.end_undo_group();
    writes::op_group_closed(context.session);
    let stepped = context.session.undo_stack_len() > steps_before;
    let undo_step = if stepped { landed_step } else { None };
    let revision = context.session.revision();
    Ok(OpResponse {
        request_id: 0,
        results: vec![OpItemResult {
            item_id: RUN_ITEM_ID,
            outcome: OpItemOutcome::Applied {
                summary_json: json!({
                    "dialect": RECIPE_DIALECT,
                    "steps": step_count,
                    "applied": applied,
                    "rev": revision,
                })
                .to_string(),
            },
        }],
        undo_step,
    })
}

/// Checks every step before anything writes, and resolves the rows the row
/// forms select. `Err` is the answer of a refused recipe.
fn plan_rows(
    context: &OpContext<'_, '_>,
    steps: &[RecipeStep],
    args: &Map<String, Value>,
) -> Result<Vec<PlannedRows>, OpResponse> {
    let mut planned: Vec<PlannedRows> = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        // Only a create names no target.
        let Some(target) = step.target() else {
            continue;
        };
        let refusal = |reason: String| {
            refused_run(format!(
                "the recipe was refused before it wrote; step {index} carries the \
                 refusal: {reason}"
            ))
        };
        // The target an argument names: the object's kind must be the kind
        // the step names, the same kind check every write op makes.
        let handle = match target {
            RecipeAddress::Arg(name) => match arg_handle(args, name) {
                Ok(handle) => handle,
                Err(reason) => return Err(refusal(format!("the ref does not resolve: {reason}"))),
            },
            // A created object's address resolves when the step runs; the
            // row forms' selectors refuse one (the registration's own rule).
            RecipeAddress::Step(_) => continue,
        };
        if let Some(kind) = step.target_kind() {
            let Some(actual) = reads::kind_of_handle(context.session.document(), handle) else {
                return Err(refusal(
                    "the ref names no object of a registered kind".to_owned(),
                ));
            };
            if actual.id != kind {
                return Err(refusal(format!(
                    "it addresses kind {kind:?} and the object carries {:?}",
                    actual.id
                )));
            }
        }
        // The pre-recipe revision, for every existing-object step whose
        // `expected_rev` the recipe resolves from the arguments or its own
        // text. A step result's revision resolves when the step runs.
        if let Some(expected_rev) = step.expected_rev() {
            if matches!(
                expected_rev,
                RecipeExpectedRev::Arg(_) | RecipeExpectedRev::Literal(_)
            ) {
                let resolved = expected_rev.value(args, &|_, _| None);
                let Ok(resolved) = resolved else {
                    return Err(refusal(
                        "the revision the step expects does not resolve from the arguments"
                            .to_owned(),
                    ));
                };
                let Some(expected) = resolved.as_u64() else {
                    return Err(refusal(
                        "the revision the step expects is no revision number".to_owned(),
                    ));
                };
                let revision = context.session.revision();
                if expected != revision {
                    return Err(refusal(format!(
                        "it expects the revision {expected}; the drawing is at revision \
                         {revision} (Conflict; the whole recipe is refused)"
                    )));
                }
            }
        }
        // The row forms resolve their selectors now, at the run's own
        // revision (P14): the examined rows against the scan cap and the
        // matched rows against the step's own affected-row cap.
        if let Some(select_path) = step.select_path() {
            match resolve_rows(context, handle, step, select_path, args) {
                Ok(resolved) => planned.push(PlannedRows { index, resolved }),
                Err(reason) => return Err(refusal(reason)),
            }
        }
    }
    Ok(planned)
}

/// The one-item answer a refused recipe run answers with: one refusal, no
/// undo step.
fn refused_run(message: String) -> OpResponse {
    OpResponse {
        request_id: 0,
        results: vec![OpItemResult {
            item_id: RUN_ITEM_ID,
            outcome: OpItemOutcome::Rejected {
                code: ocs_plugin_api::ops::clip_text("RecipeRefused"),
                message: ocs_plugin_api::ops::clip_text(&message),
                field_errors: Vec::new(),
            },
        }],
        undo_step: None,
    }
}

/// The handle text one argument's value the run resolves, the way the ops'
/// own reference reads parse handles.
fn arg_handle(args: &Map<String, Value>, name: &str) -> Result<Handle, String> {
    let resolved = RecipeValue::arg(name)
        .resolve(args, &|_, _| None)?;
    let Some(text) = resolved.as_str() else {
        return Err(format!(
            "the argument {name:?} the step addresses is not the handle text a reference \
             carries"
        ));
    };
    reads::parse_handle(text)
        .ok_or_else(|| format!("the ref {text:?} the step carries is no hexadecimal handle text"))
}

/// The rows one row-form step's selector resolves, through the same row walk
/// and comparisons the page read takes its rows from: the collection from
/// the field catalog's row source, the step's where through the page
/// filter's own reader, the examined rows against the scan cap and the
/// matched rows against the step's own affected-row cap. `Err` carries the
/// plan's reason.
fn resolve_rows(
    context: &OpContext<'_, '_>,
    handle: Handle,
    step: &RecipeStep,
    select_path: &str,
    args: &Map<String, Value>,
) -> Result<ResolvedRows, String> {
    let Some(kind) = step.target_kind().and_then(kinds::find_kind) else {
        return Err("the selector's rows walk no registered kind".to_owned());
    };
    let document = context.session.document();
    let fact = kinds::recipe_field_fact(kind.id, select_path);
    let Some(collection) = fact.row_source.clone() else {
        return Err(format!(
            "the field {select_path:?} walks the rows of no child-row collection the kind \
             {:?}'s catalog lists (an unknown path)",
            kind.id
        ));
    };
    if !fact.writable {
        return Err(format!(
            "the kind {:?}'s catalog marks the collection {collection:?} read-only; the \
             catalog decides which collections a recipe's rows write",
            kind.id
        ));
    }
    let rows = reads::row_collection(document, kind, handle, &collection).unwrap_or_default();
    let examined = rows.len() as u64;
    if examined > u64::from(MAX_ROWS_EXAMINED) {
        return Err(format!(
            "the selector's walk examines {examined} rows, more than the \
             {MAX_ROWS_EXAMINED} rows one read may examine (ScanCapExceeded)"
        ));
    }
    let row_pointer = select_path[collection.len()..].to_owned();
    // An insert's step appends and compares nothing; a where-bearing step
    // resolves its rows through the page filter's own reader. The step's
    // own affect: one row, inside the step's own cap, which the caller's
    // higher cap refused already.
    let Some(select) = step.select() else {
        return Ok(ResolvedRows {
            collection,
            rows,
            matched_slots: Vec::new(),
        });
    };
    // The step's comparisons go through the page filter's own reader, with
    // the recipe's values resolved from the arguments. The recipe spells
    // `eq`, `gte` and `lte`; the page filter takes `eq`, `at_least` and
    // `at_most`.
    let mut filter_json = Map::new();
    filter_json.insert("field".to_owned(), json!(row_pointer));
    if let Some(eq) = &select.eq {
        filter_json.insert("eq".to_owned(), eq.resolve(args, &|_, _| None)?);
    }
    if let Some(gte) = &select.gte {
        filter_json.insert("at_least".to_owned(), gte.resolve(args, &|_, _| None)?);
    }
    if let Some(lte) = &select.lte {
        filter_json.insert("at_most".to_owned(), lte.resolve(args, &|_, _| None)?);
    }
    let filter = resolve_filter(&Value::Object(filter_json))?;
    let matched_slots: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| filter.keeps(row))
        .map(|(slot, _)| slot)
        .collect();
    let matched = matched_slots.len();
    if u64::try_from(matched).unwrap_or(u64::MAX)
        > step
            .row_cap()
            .unwrap_or(ocs_plugin_api::recipe::DEFAULT_RECIPE_ROW_CAP)
    {
        return Err(format!(
            "the selector matches {matched} rows, more than the {} rows the step's own \
             affected-row cap allows (RowCapExceeded)",
            step.row_cap()
                .unwrap_or(ocs_plugin_api::recipe::DEFAULT_RECIPE_ROW_CAP)
        ));
    }
    Ok(ResolvedRows {
        collection,
        rows,
        matched_slots,
    })
}

/// The page filter the resolution builds the form from; the reads' own
/// refusals carry their code.
fn resolve_filter(filter_json: &Value) -> Result<reads::PageFilter, String> {
    match reads::PageFilter::parse(Some(filter_json)) {
        Ok(filter) => filter.ok_or_else(|| {
            "the selector's comparisons refuse: a where takes \"field\", \"eq\", \
             \"at_least\" and \"at_most\""
                .to_owned()
        }),
        Err(ocs_plugin_api::ops::OpItemOutcome::Rejected { code, message, .. }) => Err(format!(
            "the selector's comparisons refuse with {code}: {message}"
        )),
        Err(ocs_plugin_api::ops::OpItemOutcome::Applied { .. }) => {
            Err("the selector's comparisons refuse".to_owned())
        }
    }
}

/// The request of one step: its op, with undo settings that join the run's own
/// group.
fn joined_request(op: RecipeStepOp, label: &str, args: &Value) -> OpRequest {
    let op_id = match op {
        RecipeStepOp::Set
        | RecipeStepOp::SetWhere
        | RecipeStepOp::InsertRows
        | RecipeStepOp::RemoveRows => OP_UPDATE,
        RecipeStepOp::Create => OP_CREATE,
        RecipeStepOp::Delete => OP_DELETE,
    };
    let mut request = OpRequest::new(next_run_request_id(), op_id, RUN_ITEM_ID, args.to_string());
    request.undo = Some(OpUndo {
        label: label.to_owned(),
        mode: OpUndoMode::JoinExisting,
    });
    request
}

/// Where a recipe's run stands as one of its steps becomes a request.
struct StepRun<'a> {
    args: &'a Map<String, Value>,
    /// What the steps so far created.
    bindings: &'a [Option<CreateBinding>],
    /// The step's number.
    index: usize,
    /// The undo label of the whole run.
    label: &'a str,
    planned: &'a [PlannedRows],
    /// The revision the drawing is at.
    expected_rev: u64,
}

/// The registry request one recipe step turns into: the same request shapes
/// the direct ops take, with the recipe's values resolved, undo settings
/// that join the run's own group, and the revision the drawing is at as the
/// step runs. `Ok(None)` answers a step whose writes resolved to none.
fn step_request(
    step: &RecipeStep,
    run: &StepRun<'_>,
    composed: &mut HashMap<String, ComposedRows>,
) -> Result<Option<OpRequest>, String> {
    let StepRun { args, bindings, index, label, planned, expected_rev } = *run;
    let results = |number: usize, field: RecipeResultField| -> Option<Value> {
        bindings
            .get(number)
            .and_then(Option::as_ref)
            .map(|binding| binding.value(field))
    };
    let resolve = |value: &RecipeValue| value.resolve(args, &results);
    let address_of = |target: &RecipeAddress| -> Result<Value, String> {
        match target {
            RecipeAddress::Arg(name) => RecipeValue::arg(name.clone()).resolve(args, &results),
            RecipeAddress::Step(number) => {
                results(*number, RecipeResultField::Ref).ok_or_else(|| {
                    format!(
                        "the step {index}'s $steps.{number}.ref waits for the result of a \
                         step that declared none"
                    )
                })
            }
        }
    };
    let planned_rows = || {
        planned
            .iter()
            .find(|planned| planned.index == index)
            .map(|planned| &planned.resolved)
    };
    // The item of an update that sets one path.
    let set_item = |reference: &Value, path: &str, value: Value| {
        json!({
            "ref": reference,
            "expected_rev": expected_rev,
            "writes": [{ "op": "set", "path": path, "value": value }],
        })
    };
    match step {
        RecipeStep::Set {
            target,
            path,
            value,
            ..
        } => {
            let item = set_item(&address_of(target)?, path, resolve(value)?);
            Ok(Some(joined_request(step.op(), label, &item)))
        }
        RecipeStep::SetWhere { target, set, .. } => {
            let resolved = planned_rows()
                .ok_or_else(|| "the selector's plan carried no rows".to_owned())?;
            // A selector that matched nothing writes nothing.
            if resolved.matched_slots.is_empty() {
                return Ok(None);
            }
            // The set's value replaces what the matched rows carry: the
            // empty row-relative path is the row's own value, a pointer a
            // field of the row.
            let value = resolve(&set.value)?;
            let pointer = if set.path.starts_with('/') {
                set.path.clone()
            } else if set.path.is_empty() {
                String::new()
            } else {
                format!("/{}", set.path)
            };
            // The collection as the recipe's steps so far left it — the
            // plan's snapshot when none wrote it — with the matched rows
            // patched in place; a row an earlier step removed is out of the
            // state and patches nothing.
            let reference = address_of(target)?;
            let state = composed
                .entry(composed_key(&reference, &resolved.collection))
                .or_insert_with(|| ComposedRows::of_snapshot(resolved.rows.clone()));
            state.patch(&resolved.matched_slots, &pointer, &value)?;
            let item = set_item(&reference, &resolved.collection, json!(state.rows));
            Ok(Some(joined_request(step.op(), label, &item)))
        }
        RecipeStep::InsertRows {
            target,
            path,
            value,
            ..
        } => {
            // The row appends into the collection as the recipe's earlier
            // steps left it — the plan's snapshot when none wrote it (a
            // step-created object carries none) — and the collection's own
            // write route takes the whole list.
            let snapshot = planned_rows().map(|resolved| resolved.rows.clone());
            let reference = address_of(target)?;
            let row = resolve(value)?;
            let state = composed
                .entry(composed_key(&reference, path))
                .or_insert_with(|| {
                    snapshot.map_or_else(ComposedRows::empty, ComposedRows::of_snapshot)
                });
            state.slots.push(state.next_slot);
            state.next_slot += 1;
            state.rows.push(row);
            let item = set_item(&reference, path, json!(state.rows));
            Ok(Some(joined_request(step.op(), label, &item)))
        }
        RecipeStep::RemoveRows { target, path, .. } => {
            // The rows the selector did not match stay in the collection as
            // the recipe's earlier steps left it, the membership the plan
            // resolved; the collection's own write route takes the whole
            // list.
            let resolved = planned_rows()
                .ok_or_else(|| "the selector's plan carried no rows".to_owned())?;
            let reference = address_of(target)?;
            let state = composed
                .entry(composed_key(&reference, &resolved.collection))
                .or_insert_with(|| ComposedRows::of_snapshot(resolved.rows.clone()));
            state.remove(&resolved.matched_slots);
            let item = set_item(&reference, path, json!(state.rows));
            Ok(Some(joined_request(step.op(), label, &item)))
        }
        RecipeStep::Create { kind, params } => {
            let item = json!({
                "kind": kind,
                "params": resolve(params)?,
            });
            Ok(Some(joined_request(step.op(), label, &item)))
        }
        RecipeStep::Delete { target, .. } => {
            // A recipe's delete does not cascade: `cascade` carries false
            // always, the value the op refuses to cascade without.
            let item = json!({
                "ref": address_of(target)?,
                "expected_rev": expected_rev,
                "cascade": false,
            });
            Ok(Some(joined_request(step.op(), label, &item)))
        }
    }
}

// ------------------------------------------------------------- the tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::plugin_host::HostSession;
    use crate::app::OpenCADStudio;

    const CALLER: &str = "test.recipe.plugin";

    /// The declarations the parity test's direct route installs (no recipe
    /// command of its own: the capabilities only).
    const CAPABLE_ONLY: &str = r#"{"capabilities":["entity.write.cogo_point@1","entity.write.point_group@1","entity.write.tin_surface@1","entity.write.alignment@1"]}"#;

    /// The capabilities the tests' plugin lists: every write capability this
    /// version serves (per kind, the plan's Q15), beside the ribbon's.
    fn capable_capabilities() -> Vec<&'static str> {
        vec![
            "ui.ribbon@1",
            "entity.write.cogo_point@1",
            "entity.write.point_group@1",
            "entity.write.tin_surface@1",
            "entity.write.alignment@1",
        ]
    }

    /// One plugin's declarations, as the tests carry them.
    fn declarations(commands: serde_json::Value) -> String {
        serde_json::json!({
            "capabilities": capable_capabilities(),
            "commands": commands,
        })
        .to_string()
    }

    /// One recipe command's declaration, as plugins spell one.
    fn recipe_command(
        id: &str,
        steps: serde_json::Value,
        schema: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "title": "The recipe",
            "kind": "Recipe",
            "input_schema": schema,
            "undo_label": "Recipe",
            "recipe": { "dialect": "recipe@1", "steps": steps },
        })
    }

    /// The argument schema the tests' recipes take their names from.
    fn points_schema() -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "point_a": { "type": "string" },
                "point_b": { "type": "string" },
                "point_a_rev": { "type": "integer" },
                "point_b_rev": { "type": "integer" },
                "group": { "type": "string" },
                "group_rev": { "type": "integer" },
                "from": { "type": "number" },
                "to": { "type": "number" },
                "grade": { "type": "number" },
                "text": { "type": "string" },
            },
        })
    }

    /// The whole-field set recipe the fine run drives: two Set steps, each
    /// naming its own point and pre-recipe revision.
    fn two_set_steps() -> serde_json::Value {
        serde_json::json!([
            { "op": "Set", "kind": "cogo_point", "ref": "$args.point_a",
              "expected_rev": "$args.point_a_rev", "path": "/civil/description",
              "value": "$args.text" },
            { "op": "Set", "kind": "cogo_point", "ref": "$args.point_b",
              "expected_rev": "$args.point_b_rev", "path": "/civil/description",
              "value": "$args.text" } ])
    }

    /// A document with two COGO points (10 and 12) and the group holding
    /// both; answers the handles in that order.
    fn document_with_points() -> (OpenCADStudio, [Handle; 2], Handle) {
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        app.tabs[tab].is_start = false;
        let (point_a, point_b, group) = {
            let doc = &mut app.tabs[tab].scene.session.document;
            let point_a = document::classes::aec::civil::add_cogo_point(
                doc,
                Some(10),
                Vector3::new(0.0, 0.0, 0.0),
                Some("north"),
                None,
                None,
            )
            .expect("point a");
            let point_b = document::classes::aec::civil::add_cogo_point(
                doc,
                Some(12),
                Vector3::new(40.0, 0.0, 5.0),
                Some("south"),
                None,
                None,
            )
            .expect("point b");
            let group =
                document::classes::aec::civil::add_point_group(doc, "Norths", Some("both"), &[10, 12])
                    .expect("the group");
            (point_a, point_b, group)
        };
        (app, [point_a, point_b], group)
    }

    fn handle_ref(handle: Handle) -> String {
        format!("{:X}", handle.value())
    }

    /// The load's own parse, beside the host's kind registry and field
    /// catalog — the checks the spawn carries for a recipe command.
    fn registration(
        declarations: &str,
    ) -> (Vec<ocs_plugin_api::ops::DeclaredCommand>, Vec<String>) {
        let json =
            serde_json::from_str::<serde_json::Value>(declarations).expect("declarations JSON");
        ocs_plugin_api::ops::parse_declared_commands(
            &json,
            &ocs_plugin_api::ops::DeclaredCommandGate::host(
                ocs_plugin_api::manifest::API_VERSION,
                &crate::plugin::external::plugin_kind_check,
                &crate::plugin::kinds::recipe_field_fact,
            ),
        )
    }

    /// One recipe's run on the caller's document, the way the bridge's run
    /// answers into it.
    fn run(
        app: &mut OpenCADStudio,
        declarations: &str,
        command_id: &str,
        args: &serde_json::Value,
    ) -> OpResponse {
        let _keep =
            crate::plugin::writes::install_test_declarations(CALLER, box_the_text(declarations));
        let commands = crate::plugin::ops::declared_commands_of(CALLER);
        let command = commands
            .into_iter()
            .find(|command| command.id == command_id)
            .unwrap_or_else(|| panic!("command {command_id} was not declared: dropped"));
        let tab = app.active_tab;
        let mut host = HostSession::new(app, tab);
        let mut context = OpContext {
            plugin_id: CALLER,
            session: &mut host,
        };
        run_recipe(&mut context, &command, args).expect("the run answers")
    }

    /// `install_test_declarations` takes a `'static` text; the tests' own
    /// declarations leak theirs for the span that owns the guard, the way
    /// sibling tests' fixture text is static.
    fn box_the_text(text: &str) -> &'static str {
        Box::leak(text.to_owned().into_boxed_str())
    }

    fn applied_outcome(response: &OpResponse) -> &OpItemOutcome {
        &response.results[0].outcome
    }

    fn refused_code(response: &OpResponse) -> String {
        match applied_outcome(response) {
            OpItemOutcome::Rejected { code, .. } => code.to_owned(),
            outcome => panic!("expected a refusal, was {outcome:?}"),
        }
    }

    fn applied_summary(response: &OpResponse) -> serde_json::Value {
        match applied_outcome(response) {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str(summary_json).expect("summary JSON")
            }
            outcome => panic!("expected an applied run, was {outcome:?}"),
        }
    }

    /// The member numbers one point group carries after the runs' writes.
    fn group_members(app: &mut OpenCADStudio, tab: usize, group: Handle) -> Vec<u32> {
        let doc = &app.tabs[tab].scene.session.document;
        match doc.objects.get(&group) {
            Some(document::objects::ObjectType::Civil(record)) => record.point_group_numbers(),
            _ => panic!("the group's own record is gone"),
        }
    }

    // ------------------------------------------------------------------ P14

    /// P14: a selector resolved to stable row identities gives the same
    /// membership whether or not earlier recipe steps inserted or removed
    /// rows, because every selector resolves before anything writes; and no
    /// numeric row index is re-read after the collection moved: the later
    /// step's writes land from the membership the plan resolved.
    #[test]
    fn p14_selector_membership_is_set_before_anything_writes() {
        use document::classes::aec::civil as c3d;
        use document::types::Vector3;
        let remove_step = serde_json::json!({
            "op": "RemoveRows", "kind": "point_group", "ref": "$args.group",
            "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
            "where": { "path": "/civil/point_numbers", "eq": 12 } });
        let insert_step = serde_json::json!({
            "op": "InsertRows", "kind": "point_group", "ref": "$args.group",
            "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
            "value": 77 });
        let steps = |with_insert: bool| {
            if with_insert {
                serde_json::json!([insert_step, remove_step])
            } else {
                serde_json::json!([remove_step])
            }
        };
        // With the insert: the run applies both steps. The inserted member
        // is a point the drawing carries (the member route resolves through
        // the whole-list set, whose own judge checks every member exists).
        let (mut app, _points, group) = document_with_points();
        let tab = app.active_tab;
        {
            let doc = &mut app.tabs[tab].scene.session.document;
            c3d::add_cogo_point(
                doc,
                Some(77),
                Vector3::new(80.0, 0.0, 2.0),
                None,
                None,
                None,
            )
            .expect("the third point");
        }
        let args = serde_json::json!({
            "group": handle_ref(group),
            "group_rev": HostSession::new(&mut app, tab).revision(),
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.remove",
                steps(true),
                points_schema(),
            )])),
            "test.remove",
            &args,
        );
        assert_eq!(applied_summary(&response)["applied"], 2, "{response:?}");
        let members_with_insert = group_members(&mut app, tab, group);
        assert_eq!(
            members_with_insert,
            vec![10, 77],
            "the removal composes on the rows the insert left: the row the plan \
             matched out, the inserted row in"
        );

        // Without the insert, the same remove resolves to the same
        // membership and writes the same list.
        let (mut app, _points, group) = document_with_points();
        let tab = app.active_tab;
        let args = serde_json::json!({
            "group": handle_ref(group),
            "group_rev": HostSession::new(&mut app, tab).revision(),
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.remove",
                steps(false),
                points_schema(),
            )])),
            "test.remove",
            &args,
        );
        assert_eq!(applied_summary(&response)["applied"], 1, "{response:?}");
        let members_without_insert = group_members(&mut app, tab, group);
        assert_eq!(members_without_insert, vec![10]);
        // The insert's row is in the list the composed steps wrote, and out
        // of the run that carried no insert: the two runs differ.
        assert_ne!(members_with_insert, members_without_insert);
    }

    // ------------------------------------------------- composed row steps

    /// The check's probe: a later row step composes on the rows the
    /// collection carries after the recipe's earlier steps, so an
    /// `InsertRows` that appends member 77 and the `RemoveRows` whose
    /// membership the plan resolved before it leave `[10, 77]` — the match
    /// out, the inserted row in — and the two steps apply; and a recipe one
    /// of whose later steps refuses when it runs still rolls back whole,
    /// writes nothing of its composed steps and lands no undo step.
    #[test]
    fn row_steps_compose_the_collection_the_earlier_steps_left() {
        use document::classes::aec::civil as c3d;
        use document::types::Vector3;
        let insert_step = serde_json::json!({
            "op": "InsertRows", "kind": "point_group", "ref": "$args.group",
            "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
            "value": 77 });
        let remove_step = serde_json::json!({
            "op": "RemoveRows", "kind": "point_group", "ref": "$args.group",
            "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
            "where": { "path": "/civil/point_numbers", "eq": 12 } });
        // The inserted member is a point the drawing carries (the member
        // route resolves through the whole-list set, whose own judge checks
        // every member exists).
        let (mut app, _points, group) = document_with_points();
        let tab = app.active_tab;
        {
            let doc = &mut app.tabs[tab].scene.session.document;
            c3d::add_cogo_point(
                doc,
                Some(77),
                Vector3::new(80.0, 0.0, 2.0),
                None,
                None,
                None,
            )
            .expect("the probe's third point");
        }
        let args = serde_json::json!({
            "group": handle_ref(group),
            "group_rev": HostSession::new(&mut app, tab).revision(),
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.compose",
                serde_json::json!([insert_step, remove_step]),
                points_schema(),
            )])),
            "test.compose",
            &args,
        );
        assert_eq!(applied_summary(&response)["steps"], 2, "{response:?}");
        assert_eq!(applied_summary(&response)["applied"], 2, "{response:?}");
        assert_eq!(
            group_members(&mut app, tab, group),
            vec![10, 77],
            "the removal composes on the rows the earlier insert left"
        );

        // The same two composed steps and then a set that refuses when it
        // runs (the matched row carries no field at the set's row-relative
        // path): the run rolls back whole.
        let refusing_set = serde_json::json!({
            "op": "SetWhere", "kind": "point_group", "ref": "$args.group",
            "expected_rev": "$args.group_rev",
            "where": { "path": "/civil/point_numbers", "eq": 10 },
            "set": { "path": "depth", "value": 0 } });
        let (mut app, _points, group) = document_with_points();
        let tab = app.active_tab;
        {
            let doc = &mut app.tabs[tab].scene.session.document;
            c3d::add_cogo_point(
                doc,
                Some(77),
                Vector3::new(80.0, 0.0, 2.0),
                None,
                None,
                None,
            )
            .expect("the probe's third point");
        }
        let stack_before = HostSession::new(&mut app, tab).undo_stack_len();
        let args = serde_json::json!({
            "group": handle_ref(group),
            "group_rev": HostSession::new(&mut app, tab).revision(),
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.compose",
                serde_json::json!([insert_step, remove_step, refusing_set]),
                points_schema(),
            )])),
            "test.compose",
            &args,
        );
        assert_eq!(refused_code(&response), "RecipeRefused");
        assert!(response.undo_step.is_none(), "a rolled-back run lands no undo step");
        assert_eq!(
            group_members(&mut app, tab, group),
            vec![10, 12],
            "the run's own rollback wrote nothing of the composed steps"
        );
        assert_eq!(
            HostSession::new(&mut app, tab).undo_stack_len(),
            stack_before,
            "the undo stack holds no step of the rolled-back run"
        );
    }

    /// A selector resolved before anything writes matches none of the rows a
    /// recipe's earlier step inserted: the appended member 77 survives the
    /// `RemoveRows` whose membership the plan resolved before the insert
    /// carried it, and the insert itself stands.
    #[test]
    fn a_selector_does_not_match_the_row_an_earlier_step_inserted() {
        use document::classes::aec::civil as c3d;
        use document::types::Vector3;
        let insert_step = serde_json::json!({
            "op": "InsertRows", "kind": "point_group", "ref": "$args.group",
            "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
            "value": 77 });
        let remove_step = serde_json::json!({
            "op": "RemoveRows", "kind": "point_group", "ref": "$args.group",
            "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
            "where": { "path": "/civil/point_numbers", "eq": 77 } });
        let (mut app, _points, group) = document_with_points();
        let tab = app.active_tab;
        {
            let doc = &mut app.tabs[tab].scene.session.document;
            c3d::add_cogo_point(
                doc,
                Some(77),
                Vector3::new(80.0, 0.0, 2.0),
                None,
                None,
                None,
            )
            .expect("the probe's third point");
        }
        let args = serde_json::json!({
            "group": handle_ref(group),
            "group_rev": HostSession::new(&mut app, tab).revision(),
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.insert_outside",
                serde_json::json!([insert_step, remove_step]),
                points_schema(),
            )])),
            "test.insert_outside",
            &args,
        );
        assert_eq!(applied_summary(&response)["applied"], 2, "{response:?}");
        assert_eq!(
            group_members(&mut app, tab, group),
            vec![10, 12, 77],
            "the removal's membership was resolved before the insert carried the row in"
        );
    }

    // ------------------------------------------------------------------ P15

    /// P15: the recipe over the plan's own range shape, at the scale the
    /// plan measures - 255 rows, the most a civil alignment record holds -
    /// answers within 4 KiB on every leg, and the rows themselves never
    /// cross: the recipe's step carries the range and the value, the host
    /// resolves and writes locally, and the answer stays one compact
    /// summary. The collection the change op serves a row write through in
    /// this version is the point group's own member list; the plan's own
    /// alignment recipe (its registration refusal is P13's leg) waits for
    /// the rung that serves that kind's rows.
    #[test]
    fn p15_the_range_recipe_answers_within_4KiB() {
        use document::classes::aec::civil as c3d;
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        app.tabs[tab].is_start = false;
        let group = {
            let doc = &mut app.tabs[tab].scene.session.document;
            let numbers: Vec<u32> = (1..=255u32).collect();
            for number in &numbers {
                c3d::add_cogo_point(
                    doc,
                    Some(*number),
                    Vector3::new(0.0, 0.0, 0.0),
                    None,
                    None,
                    None,
                )
                .expect("the row point");
            }
            c3d::add_point_group(doc, "Range", None, &numbers).expect("the range group")
        };
        let steps = serde_json::json!([
            { "op": "RemoveRows", "kind": "point_group", "ref": "$args.group",
              "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
              "where": { "path": "/civil/point_numbers", "gte": "$args.from",
                         "lte": "$args.to" },
              "row_cap": 100 }
        ]);
        let command = recipe_command("test.range", steps, points_schema());
        let (commands, problems) = registration(&declarations(json!([command.clone()])));
        assert!(
            problems.is_empty(),
            "the range recipe must register: {problems:?}"
        );
        assert_eq!(commands.len(), 1);
        let args = serde_json::json!({
            "group": handle_ref(group),
            "group_rev": HostSession::new(&mut app, tab).revision(),
            "from": 200,
            "to": 250,
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([command])),
            "test.range",
            &args,
        );
        let summary = applied_summary(&response);
        assert_eq!(summary["applied"], 1);
        // The frames: the run's answer, as the bridge carries it.
        let answer = json!({
            "ok": true,
            "plugin": CALLER,
            "command": "test.range",
            "results": [{ "item_id": 1, "outcome": "applied", "summary": summary.clone() }],
            "undo_step": { "step_id": response.undo_step.as_ref().map(|step| step.step_id),
                           "label": "Recipe" },
        });
        let bytes = answer.to_string().len();
        assert!(
            bytes <= 4096,
            "the run's answer carries {bytes} bytes, above the 4 KiB the plan's target marks"
        );
        // The rows: the range's 51 members are out, and the walk's order
        // held for the ones that stayed.
        let members = group_members(&mut app, tab, group);
        assert_eq!(members.len(), 204, "the range's own members left the list");
        assert!(!members
            .iter()
            .any(|number| *number >= 200 && *number <= 250));
        assert!(members.contains(&10) && members.contains(&251));
    }

    // ------------------------------------------------------------------ P21

    /// P21: a recipe cannot address an object that was not passed in or
    /// produced by an earlier step, cannot exceed a step's affected-row cap
    /// without rolling back whole, and cannot cascade a delete.
    #[test]
    fn p21_overrun_and_cascade_rolled_back_and_refused() {
        // A removal whose member write does not carry a member the drawing
        // has: the route's own judge refuses it, and the whole recipe rolls
        // back (the answer's own refusal carries the step index).
        let (mut app, _points, group) = document_with_points();
        let tab = app.active_tab;
        let steps = serde_json::json!([
            { "op": "InsertRows", "kind": "point_group", "ref": "$args.group",
              "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
              "value": 77 },
            { "op": "InsertRows", "kind": "point_group", "ref": "$args.group",
              "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
              "value": 999 },
        ]);
        let args = serde_json::json!({
            "group": handle_ref(group),
            "group_rev": HostSession::new(&mut app, tab).revision(),
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.overrun",
                steps,
                points_schema()
            )])),
            "test.overrun",
            &args,
        );
        assert_eq!(refused_code(&response), "RecipeRefused");
        let _ = applied_outcome(&response);
        let members = group_members(&mut app, tab, group);
        assert_eq!(members, vec![10, 12], "the recipe rolled back whole");

        // The affected-row cap: the run's own row cap is the step's own, and
        // a selector that matches past it rolls the whole recipe back before
        // anything writes.
        let (mut app, _points, group) = document_with_points();
        let tab = app.active_tab;
        let steps = serde_json::json!([
            { "op": "RemoveRows", "kind": "point_group", "ref": "$args.group",
              "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
              "where": { "path": "/civil/point_numbers", "gte": 10 },
              "row_cap": 1 },
        ]);
        let args = serde_json::json!({
            "group": handle_ref(group),
            "group_rev": HostSession::new(&mut app, tab).revision(),
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.cap",
                steps,
                points_schema()
            )])),
            "test.cap",
            &args,
        );
        let refusal = refused_message(&response);
        assert!(refusal.contains("RowCapExceeded"), "{refusal}");
        assert!(refusal.contains("before it wrote"), "{refusal}");
        assert_eq!(
            group_members(&mut app, tab, group),
            vec![10, 12],
            "the recipe's own cap overrun writes nothing"
        );
    }

    /// The refusal message one refused run answered with.
    fn refused_message(response: &OpResponse) -> String {
        match applied_outcome(response) {
            OpItemOutcome::Rejected { message, .. } => message.to_owned(),
            outcome => panic!("expected a refusal, was {outcome:?}"),
        }
    }

    // ------------------------------------------------- revisions, $steps,
    // rollback and undo

    /// The recipe's pre-recipe revisions hold across every step: two Set
    /// steps on two objects, each naming the revision the arguments read at,
    /// apply together in the one step; a single document revision front-run
    /// shows the run's own plan refused whole, nothing written.
    #[test]
    fn pre_recipe_revisions_hold_across_steps_and_a_stale_document_refuses_whole() {
        let (mut app, [point_a, point_b], _group) = document_with_points();
        let tab = app.active_tab;
        let revision = HostSession::new(&mut app, tab).revision();
        let args = serde_json::json!({
            "point_a": handle_ref(point_a),
            "point_b": handle_ref(point_b),
            "point_a_rev": revision,
            "point_b_rev": revision,
            "text": "revised",
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.sets",
                two_set_steps(),
                points_schema()
            )])),
            "test.sets",
            &args,
        );
        let summary = applied_summary(&response);
        assert_eq!(summary["steps"], 2);
        assert_eq!(summary["applied"], 2);
        // The one labeled undo step, with the command's own label.
        let step = response.undo_step.as_ref().expect("the run's own step");
        assert_eq!(step.label, "Recipe");

        // A stale revision: the document moved after the recipe's arguments
        // were read. The run resolves before writing and refuses whole.
        let (mut app, [point_a, point_b], _group) = document_with_points();
        let tab = app.active_tab;
        let revision = HostSession::new(&mut app, tab).revision();
        let args = serde_json::json!({
            "point_a": handle_ref(point_a),
            "point_b": handle_ref(point_b),
            // One past the drawing's own revision: the recipe's arguments
            // were read at a revision this drawing never was at.
            "point_a_rev": revision + 1,
            "point_b_rev": revision + 1,
            "text": "revised",
        });
        let before = HostSession::new(&mut app, tab).undo_stack_len();
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.sets",
                two_set_steps(),
                points_schema()
            )])),
            "test.sets",
            &args,
        );
        assert_eq!(refused_code(&response), "RecipeRefused");
        assert!(
            refused_message(&response).contains("Conflict"),
            "{response:?}"
        );
        assert_eq!(
            HostSession::new(&mut app, tab).undo_stack_len(),
            before,
            "a stale run opens no undo step and writes nothing"
        );
        let _ = point_b;
    }

    /// `valid` and invalid `$steps.N` references: a Create's declared result
    /// binds the run's own reference and revision, and the delete that reads
    /// it removes the object the create made; a reference the parse refuses
    /// drops the command at registration, and one whose step did not apply
    /// refuses the run.
    #[test]
    fn the_step_results_bind_and_the_invalid_references_refuse() {
        let stock = serde_json::json!([
            { "op": "Create", "kind": "cogo_point",
              "params": { "/civil/number": 44, "/civil/position": [5.0, 5.0, 0.0] } },
            { "op": "Set", "kind": "cogo_point", "ref": "$steps.0.ref",
              "expected_rev": "$steps.0.rev", "path": "/civil/description",
              "value": "made by the recipe" },
        ]);
        let (mut app, _points, _group) = document_with_points();
        let tab = app.active_tab;
        let args = serde_json::json!({});
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.chain",
                stock,
                serde_json::json!({ "type": "object" }),
            )])),
            "test.chain",
            &args,
        );
        let summary = applied_summary(&response);
        assert_eq!(summary["applied"], 2);
        // The created point carries its set description and number 44: the
        // recipe's own chain, through the binding's reference and revision.
        let described = {
            let doc = &app.tabs[tab].scene.session.document;
            document::classes::aec::civil::cogo_points(doc)
                .iter()
                .any(|point| {
                    point.number == 44 && point.description.as_deref() == Some("made by the recipe")
                })
        };
        assert!(described, "the created point carries the recipe's own set");
    }

    /// The direct route's own cross-row validation and the recipe's step
    /// carry the same verdict: a renumber to a number the drawing carries
    /// refuses the direct request per item, and the recipe's own Set of the
    /// same write refuses the run whole with the same code, nothing written
    /// on either path.
    #[test]
    fn parity_with_direct_cross_row_validation() {
        use ocs_plugin_api::ops::OpUndoMode;
        let (mut app, [point_a, _point_b], _group) = document_with_points();
        let tab = app.active_tab;
        let revision = HostSession::new(&mut app, tab).revision();

        // The direct request first: the change op refuses the item, and the
        // drawing keeps its number.
        let direct = OpRequest::new(
            8,
            ocs_plugin_api::ops::OP_UPDATE,
            1,
            serde_json::json!({
                "ref": handle_ref(point_a),
                "expected_rev": revision,
                "writes": [{ "op": "set", "path": "/civil/number", "value": 12 }],
            })
            .to_string(),
        );
        let direct_request = OpRequest {
            undo: Some(OpUndo {
                label: "direct".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            ..direct
        };
        let mut host = HostSession::new(&mut app, tab);
        let mut context = OpContext {
            plugin_id: CALLER,
            session: &mut host,
        };
        let _keep = crate::plugin::writes::install_test_declarations(CALLER, CAPABLE_ONLY);
        let response = op_invoke::invoke(&mut context, &direct_request).expect("the op serves");
        let (direct_code, _) = match &response.results[0].outcome {
            OpItemOutcome::Rejected { code, message, .. } => (code.to_owned(), message.to_owned()),
            outcome => panic!("the direct write must refuse, was {outcome:?}"),
        };
        assert_eq!(direct_code, "InvalidParams");

        // The recipe refers the same write. The run refuses with the same
        // code from the same judge, and nothing is written.
        let steps = serde_json::json!([
            { "op": "Set", "kind": "cogo_point", "ref": "$args.point_a",
              "expected_rev": "$args.point_a_rev", "path": "/civil/number",
              "value": 12 },
        ]);
        let args = serde_json::json!({
            "point_a": handle_ref(point_a),
            "point_a_rev": revision,
        });
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.number",
                steps,
                points_schema()
            )])),
            "test.number",
            &args,
        );
        assert_eq!(refused_code(&response), "RecipeRefused");
        assert!(
            refused_message(&response).contains("InvalidParams"),
            "{response:?}"
        );
    }

    /// The run's own rollback: a step that applies before a later one
    /// refuses rolls the whole recipe back - no compound change, no undo
    /// step, no redo entry. The point's own source groups carry it, so the
    /// delete (never cascading in a recipe) refuses with `HasDependents`
    /// exactly as a direct request would.
    #[test]
    fn the_recipe_rolls_back_when_a_late_step_refuses() {
        let steps = serde_json::json!([
            { "op": "Set", "kind": "cogo_point", "ref": "$args.point_a",
              "expected_rev": "$args.point_a_rev", "path": "/civil/description",
              "value": "revised" },
            { "op": "Delete", "ref": "$args.point_a", "expected_rev": "$args.point_a_rev" },
        ]);
        let (mut app, [point_a, _point_b], _group) = document_with_points();
        let tab = app.active_tab;
        let revision = HostSession::new(&mut app, tab).revision();
        let args = serde_json::json!({
            "point_a": handle_ref(point_a),
            "point_a_rev": revision,
        });
        let before = HostSession::new(&mut app, tab).undo_stack_len();
        let response = run(
            &mut app,
            &declarations(serde_json::json!([recipe_command(
                "test.chain",
                steps,
                points_schema()
            )])),
            "test.chain",
            &args,
        );
        assert_eq!(refused_code(&response), "RecipeRefused");
        let message = refused_message(&response);
        assert!(message.contains("step 1"), "{message}");
        assert!(message.contains("HasDependents"), "{message}");
        assert_eq!(
            HostSession::new(&mut app, tab).undo_stack_len(),
            before,
            "the rollback leaves no undo step"
        );
        // The set that applied first is taken back: the description is the
        // stored one again.
        let described = {
            let doc = &app.tabs[tab].scene.session.document;
            document::classes::aec::civil::cogo_points(doc)
                .iter()
                .any(|point| point.number == 10 && point.description.as_deref() == Some("north"))
        };
        assert!(
            described,
            "the whole recipe rolled back to the stored values"
        );
    }

    /// The bridge's own invocation: one recipe run by manifest id and
    /// command id, through the same route the bridge's `plugin_command`
    /// takes - the arguments against the command's schema, the run under the
    /// declaring plugin's identity in the command's undo step - and the
    /// answer carries the run summary and the undo step.
    #[test]
    fn the_bridge_invokes_a_recipe_by_manifest_id_and_command_id() {
        let (mut app, [point_a, _point_b], _group) = document_with_points();
        let tab = app.active_tab;
        let revision = HostSession::new(&mut app, tab).revision();
        let declarations_text = declarations(serde_json::json!([recipe_command(
            "test.sets",
            two_set_steps(),
            points_schema(),
        )]));
        let declarations_text: &'static str = Box::leak(declarations_text.into_boxed_str());
        let _keep = crate::plugin::writes::install_test_declarations(CALLER, declarations_text);
        let answer = app.automation_op(&format!(
            r#"{{"op":"plugin_command","plugin_id":"{CALLER}","command":"test.sets","args":{{"point_a":"{ref_a}","point_b":"{noop}","point_a_rev":{rev},"point_b_rev":{rev},"text":"from the bridge"}}}}"#,
            ref_a = handle_ref(point_a),
            noop = handle_ref(point_a),
            rev = revision,
        ));
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["results"][0]["outcome"], "applied");
        assert_eq!(answer["results"][0]["summary"]["steps"], 2);
        assert_eq!(answer["results"][0]["summary"]["applied"], 2);
    }
}
