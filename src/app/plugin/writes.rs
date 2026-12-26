//! The create op (API v47, stage S05a): `entity.create@1`.
//!
//! A plugin creates civil objects through the host's own creation
//! functions: each request item names one kind and carries `params` whose
//! every key is a field of the kind's catalog ([`crate::plugin::kinds`])
//! that the catalog marks writable, with the value in the form
//! `entity.get@1` returns it. One item creates one object. The boundaries
//! the op keeps:
//!
//! - **Rights before work.** A plugin may create a kind only when its
//!   declarations (the JSON text its `declarations()` entry point returns,
//!   parsed once at spawn) list the capability `entity.write.<kind>@1`
//!   under `capabilities`. The host checks this against the authenticated
//!   calling plugin — the id the transport fixed for the connection, carried
//!   to this module in [`crate::plugin::ops::OpContext`]. A caller the host
//!   cannot identify, or whose declarations cannot be read, is refused (the
//!   gate is fail-closed, the way the record-write gate is).
//! - **Registry rules first.** The op is a `Mutate` registry entry: the
//!   shared caps are checked before anything runs, a best-effort request is
//!   refused, and undo settings are the op's to judge.
//! - **Applied as a whole.** The request is all-or-nothing per request:
//!   every item is validated first, and when any item is refused nothing of
//!   the request is applied — each refused item carries its own reason,
//!   each valid one a note that the request was refused because another
//!   item failed. When a creation fails while the request is being applied,
//!   the undo group the request opened is undone and every item is answered
//!   with that reason. The checks the creation functions make (a number's
//!   range and use, a name in use, a member number that does not exist)
//!   run at validation, so a failure while applying is not caused by the
//!   request's own input.
//! - **One undo step.** `undo: { label, mode }` is required, and the label
//!   must not be empty: a request whose mode is `Auto` and that has no undo
//!   group open creates inside exactly one labeled step of its own through
//!   the host's undo group functions and reports it as `undo_step`; a
//!   request whose items are all refused creates nothing and opens none.
//!   With `mode: JoinExisting`, or with `Auto` while the plugin's undo
//!   group is open, the request joins that group instead: it opens no step,
//!   its creations land in the group's single step — which the plugin
//!   closes with `end_undo_group` — and the answer's `undo_step` names that
//!   step (the identifier the host allocates to the group when a request
//!   that applies something joins it; a counter of the host process, like
//!   every step id, and the same id for every request of the gesture). The
//!   host holds one open undo group per drawing tab and binds it to the
//!   plugin that opened it; teardown closes the group when the plugin's
//!   command ends, is cancelled, or its process goes away. `JoinExisting`
//!   without an open group is refused with `NoOpenGroup`, and so is a join
//!   of a group another plugin owns. A group is bound to the document of
//!   the tab it was opened on; a request that owns its group rolls back
//!   into its own step alone. The op is served on the active tab: the
//!   request's undo step and its rollback ride the app's undo machinery,
//!   which undoes the active tab. (A gradient operation for alignments
//!   does not exist: the host has no function that changes an existing
//!   profile's grade points.)
//! - **Identity fields are host-assigned.** The host assigns handles; the
//!   item carries no identity field, and a params key naming a handle or
//!   owner path is refused with the boundary's `HostAssignedField` code.
//! - **Per-item scans.** The existence checks (a member point number, a
//!   group or surface name in use, a point number already taken) decode
//!   what they check once per item: the point database, the point group
//!   objects, the surface list.
//!
//! The kinds the first version serves: the COGO point (number, position —
//! carrying the elevation — and description), the point group (name,
//! description and the member point numbers, which must exist in the
//! drawing) and the TIN surface (name, which no other surface of the
//! drawing may carry). The alignment and the profile stay read-only: their
//! creation functions need geometry arrays the catalog does not list, and
//! inventing a form for them is a later decision. `from_entity` is not
//! served in this version — no served creation function takes an existing
//! object's handle.
//!
//! The undo step's `step_id` is a counter of the host process: it
//! increases by one per step the host's operations open, tells steps apart
//! within one run of the host, and is not stable across restarts (the
//! host's history keeps no step identifier of its own).

use std::sync::atomic::{AtomicU64, Ordering};

use document::types::Vector3;
use document::Handle;
use ocs_plugin_api::ops::{
    self, OpFieldError, OpItemOutcome, OpItemResult, OpRequest, OpResponse, OpUndoStep,
    MAX_OP_FIELD_ERRORS,
};
use serde_json::Value;

use super::kinds::{find_kind, CivilKind};
use super::ops::OpContext;
use crate::app::plugin_host::HostSession;

/// The capability a plugin's declarations must list so the host creates a
/// kind for it.
fn capability_of_kind(kind_id: &str) -> String {
    format!("entity.write.{kind_id}@1")
}

/// The gate over one plugin's declarations (pure, so tests drive it without
/// a plugin process): does the `capabilities` list carry `capability`? What
/// cannot be read is refused — fail-closed, the way `record_schema`'s
/// record-write gate refuses what it cannot read.
fn capability_verdict(
    declarations_text: Option<&str>,
    declarations_json: Option<&Value>,
    capability: &str,
) -> Result<(), String> {
    let Some(json) = declarations_json else {
        return Err(match declarations_text {
            Some(_) => {
                "the plugin's declarations are not valid JSON; the write is refused".to_owned()
            }
            None => "the plugin returns no declarations, so it lists no capabilities".to_owned(),
        });
    };
    let Some(list) = json.get("capabilities").and_then(Value::as_array) else {
        return Err("the plugin's declarations list no capabilities".to_owned());
    };
    if list.iter().any(|entry| entry.as_str() == Some(capability)) {
        Ok(())
    } else {
        Err(format!(
            "the plugin's declarations do not list {capability:?}"
        ))
    }
}

/// Whether `plugin_id` may have the host write a kind (create, change or
/// remove): its declarations must list the capability. The declarations
/// come from the plugin manager's
/// entry for the authenticated id — the same source the record-write gate
/// reads. A test can stand in for a process (a process is made only by a
/// real load, which needs a cdylib these tests do not build); production
/// never reads the stand-in.
pub(crate) fn write_allowed(plugin_id: &str, kind_id: &str) -> Result<(), String> {
    capability_granted(plugin_id, &capability_of_kind(kind_id))
}

/// Whether the declarations of `plugin_id` list `capability`; see
/// [`write_allowed`].
pub(crate) fn capability_granted(plugin_id: &str, capability: &str) -> Result<(), String> {
    let verdict = crate::plugin::external::with_manager(|manager| {
        manager.process(plugin_id).map(|process| {
            capability_verdict(
                process.declarations(),
                process.declarations_json(),
                capability,
            )
        })
    });
    // A test's installed declarations stand in for a plugin process (a
    // process can only be made by a real load, which needs a cdylib this
    // crate's tests do not build). Production never reads this.
    #[cfg(test)]
    let verdict = {
        match verdict {
            Some(verdict) => Some(verdict),
            None => TEST_DECLARATIONS
                .with(|map| map.borrow().get(plugin_id).copied())
                .map(|text| {
                    let parsed = serde_json::from_str(text).ok();
                    capability_verdict(Some(text), parsed.as_ref(), capability)
                }),
        }
    };
    match verdict {
        Some(verdict) => verdict,
        None => Err(format!(
            "plugin {plugin_id:?} is not loaded in the host's plugin manager; no write \
             capability is granted to an unknown caller"
        )),
    }
}

#[cfg(test)]
thread_local! {
    /// Declarations a test installs for one plugin id, read by
    /// [`write_allowed`] when no process carries the id. Cleared when the
    /// returned guard drops, so a failing test cannot leak into the next.
    static TEST_DECLARATIONS:
        std::cell::RefCell<std::collections::HashMap<String, &'static str>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Keeps one test's installed declarations until the test ends.
#[cfg(test)]
pub(crate) struct TestDeclarationsGuard(String);

#[cfg(test)]
impl Drop for TestDeclarationsGuard {
    fn drop(&mut self) {
        TEST_DECLARATIONS.with(|map| {
            map.borrow_mut().remove(&self.0);
        });
    }
}

/// Installs declarations for `plugin_id` for the rest of the test that
/// keeps the returned guard.
#[cfg(test)]
pub(crate) fn install_test_declarations(
    plugin_id: &str,
    declarations: &'static str,
) -> TestDeclarationsGuard {
    TEST_DECLARATIONS.with(|map| {
        map.borrow_mut().insert(plugin_id.to_owned(), declarations);
    });
    TestDeclarationsGuard(plugin_id.to_owned())
}

/// A test's installed declarations for one plugin id (see
/// [`install_test_declarations`]), read by the sibling registries that
/// parse the same text a process would carry (the declared commands, S07).
#[cfg(test)]
pub(crate) fn test_declarations(plugin_id: &str) -> Option<&'static str> {
    TEST_DECLARATIONS.with(|map| map.borrow().get(plugin_id).copied())
}

/// Every test-installed declarations text with its plugin id (see
/// [`install_test_declarations`]), for the registry that lists what
/// processes would carry (the declared commands, S07).
#[cfg(test)]
pub(crate) fn test_declarations_all() -> Vec<(String, &'static str)> {
    TEST_DECLARATIONS.with(|map| {
        map.borrow()
            .iter()
            .map(|(id, text)| (id.clone(), *text))
            .collect()
    })
}

/// Serves a well-formed `entity.create@1` request: the registry rules
/// first, then the request's undo plan, then the items — all validated, and
/// only a request whose every item passes is applied, inside one undo step
/// (or inside the plugin's open group it joins). `Err` refuses the request
/// as a whole.
pub(crate) fn entity_create(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    match ops::check_registry_rules(request) {
        Ok(None) => {}
        Ok(Some(refusal)) => return Ok(refusal),
        Err(message) => return Err(message),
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
    // Every item is validated before anything is created: the request is
    // all-or-nothing per request.
    let unrun = || refused("InternalError", "the item did not run", Vec::new());
    let document = context.session.document();
    let held = JudgedPoints::hold(document);
    let mut judged: Vec<(u32, Result<CreateArgs, OpItemOutcome>)> = request
        .items
        .iter()
        .map(|item| {
            (
                item.item_id,
                judge_item(context.plugin_id, document, &item.args_json),
            )
        })
        .collect();
    cross_item_rules(&mut judged);
    number_unnumbered_points(document, &mut judged);
    drop(held);
    if judged.iter().any(|(_, outcome)| outcome.is_err()) {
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
    // Every item passed: create inside the undo group, in request order. A
    // creation that fails anyway (the checks above make an input-caused
    // failure impossible) is answered as a failure on the items that did
    // not apply; a request that owns its group is rolled back first, so
    // nothing of it is left, while a request that joined the plugin's open
    // group cannot roll back without undoing the whole gesture's step and
    // keeps the creations that applied.
    // The gesture's step identifier is allocated now that the request is
    // known to apply something: a request refused in full must not use one
    // up.
    let join_step = join.as_ref().and_then(|()| {
        allocate_join_step(context.session).map(|step_id| {
            (step_id, open_group_label(context.session).unwrap_or_default())
        })
    });
    let mut applied: Vec<(usize, &'static str, Handle)> = Vec::new();
    let mut changes: Vec<(Handle, crate::scene::ChangeKind)> = Vec::new();
    let mut failure: Option<String> = None;
    if join.is_none() {
        let label = request
            .undo
            .as_ref()
            .map(|undo| undo.label.clone())
            .unwrap_or_default();
        context.session.begin_undo_group(&label);
    }
    let mut index = 0;
    while index < judged.len() {
        // A run of points on one layer is made in one pass: the point
        // database is read and written once for the run, not once per
        // point, which made a plugin's points slower the more the drawing
        // already had.
        let run = point_run(&judged, index);
        if run > 1 {
            let points: Vec<CreateArgs> = judged[index..index + run]
                .iter_mut()
                .map(|(_, outcome)| {
                    std::mem::replace(
                        outcome.as_mut().expect("a run holds valid points"),
                        CreateArgs::TinSurface {
                            name: String::new(),
                        },
                    )
                })
                .collect();
            let made = apply_points(context, points, &mut changes, &mut applied, index);
            index += run;
            if let Err(message) = made {
                failure = Some(message);
                break;
            }
            continue;
        }
        let at = index;
        index += 1;
        let Ok(args) = judged[at].1.as_mut() else {
            continue;
        };
        let taken = std::mem::replace(
            args,
            CreateArgs::TinSurface {
                name: String::new(),
            },
        );
        let kind_id = taken.kind_id();
        match taken.apply(context, &mut changes) {
            Ok(handle) => applied.push((at, kind_id, handle)),
            Err(message) => {
                failure = Some(message);
                break;
            }
        }
    }
    if let Some(message) = failure {
        let joined = join.is_some();
        if !joined {
            // The request owns its group: the rollback below undid its
            // creations, so every item is refused.
            context.session.op_write_rollback();
            return Ok(OpResponse {
                request_id: request.request_id,
                results: request
                    .items
                    .iter()
                    .map(|item| OpItemResult {
                        item_id: item.item_id,
                        outcome: refused(
                            "CreationFailed",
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
        // The request joined the plugin's open group: the items applied
        // before the failure keep their changes in the group's step.
        let revision = context.session.revision();
        let applied_summary = |index: usize| {
            applied
                .iter()
                .find(|(made, _, _)| *made == index)
                .map(|(_, kind_id, handle)| {
                    serde_json::json!({
                        "ref": format!("{:X}", handle.value()),
                        "kind": kind_id,
                        "rev": revision,
                    })
                    .to_string()
                })
        };
        // The creations applied before the failure are real changes on the
        // tab: the tab hears about them like on the success path.
        context.session.op_write_refresh(&changes);
        let step = match (&join, &join_step) {
            (Some(()), Some((step_id, label))) if !applied.is_empty() => Some(OpUndoStep {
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
                    outcome: match applied_summary(index) {
                        Some(summary_json) => OpItemOutcome::Applied { summary_json },
                        None => refused(
                            "CreationFailed",
                            &format!(
                                "the write failed while it was applied and the request \
                                 keeps the items applied before it: {message}"
                            ),
                            Vec::new(),
                        ),
                    },
                })
                .collect(),
            undo_step: step,
        });
    }
    if join.is_none() {
        context.session.end_undo_group();
    }
    context.session.op_write_refresh(&changes);
    // The revision the summaries report is the drawing's after the step
    // closed: the value a following `entity.get` answers with.
    let revision = context.session.revision();
    let results = judged
        .into_iter()
        .enumerate()
        .map(|(index, (item_id, outcome))| {
            // The validation verdicts are all Ok here (the request is
            // applied as a whole only when every item passed); what the
            // item became is what the apply phase recorded.
            let _ = outcome;
            OpItemResult {
                item_id,
                outcome: match applied.iter().find(|(made, _, _)| *made == index) {
                    Some((_, kind_id, handle)) => OpItemOutcome::Applied {
                        summary_json: serde_json::json!({
                            "ref": format!("{:X}", handle.value()),
                            "kind": kind_id,
                            "rev": revision,
                        })
                        .to_string(),
                    },
                    // Unreachable while every validated item is applied;
                    // this arm only keeps the match total.
                    None => unrun(),
                },
            }
        })
        .collect();
    let undo_step = match (&join, &join_step) {
        // A joined request names the open group's single step: it lands
        // when the plugin ends the group.
        (Some(()), Some((step_id, label))) => Some(OpUndoStep {
            step_id: *step_id,
            label: label.clone(),
        }),
        _ => (!applied.is_empty()).then(|| OpUndoStep {
            step_id: next_step_id(),
            label: request.undo.as_ref().map(|u| u.label.clone()).unwrap_or_default(),
        }),
    };
    Ok(OpResponse {
        request_id: request.request_id,
        results,
        undo_step,
    })
}

/// The counter behind [`next_step_id`]: the host's history keeps no step
/// identifier, so the op numbers the steps it opens itself. A counter of
/// the host process: it orders and tells apart the steps of one run, and is
/// not stable across restarts.
static STEP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The next step identifier for the write ops' undo steps — shared by
/// `entity.create@1`, `entity.update@1` and `entity.delete@1`, so the ids
/// order every step the host's operations open.
pub(crate) fn next_step_id() -> u64 {
    STEP_COUNTER.fetch_add(1, Ordering::Relaxed) + 1
}

/// Why the request cannot apply anything, or where its undo step goes,
/// checked once for all items. The write ops (`entity.create@1`,
/// `entity.update@1`, `entity.delete@1`) share the rules: undo settings
/// with a label are required (a write that applies lands one labeled step),
/// and the op is served on the active tab, whose undo the rollback can
/// drive. The mode decides the rest:
///
/// - `JoinExisting` without the plugin's open undo group is refused with
///   `NoOpenGroup`;
/// - `JoinExisting` with it — or `Auto` with it, since the host holds one
///   open group per drawing tab and binds it to the plugin that opened it —
///   joins the group: the request opens no step of its own, its changes
///   land in the group's single step, and the answer's `undo_step` names
///   that step when the group lands one;
/// - `Auto` without an open group opens the request's own step, as before;
/// - `Auto` while a scope that is not the plugin's group is open (a
///   command's pending step) is refused with `UndoGroupOpen` — joining that
///   scope's pending here would change what its gesture undoes.
pub(crate) enum UndoPlan {
    /// Open this request's own undo group with the request's label.
    Own,
    /// Join the plugin's open undo group. The gesture's step identifier is
    /// allocated only when the request is known to apply something (see
    /// [`allocate_join_step`]); the answer's `undo_step` names the group's
    /// step under the group's label — the label the step carries when the
    /// plugin ends the group.
    Join,
    /// Refuse the request with a reason for every item; nothing runs.
    Refuse(&'static str, &'static str),
}

/// The plugin undo group open on one drawing tab: the owner the opening
/// named (the host's dispatch knows the calling plugin when the group
/// opens; a group opened by a host path that carries no id is bound by the
/// request that joins it first), the identity of the open undo record, and
/// the step identifier the joined requests name once a request is known to
/// apply something.
pub(crate) struct OpenGroup {
    owner: Option<String>,
    identity: (u64, usize),
    step_id: Option<u64>,
}

/// The open plugin groups, one entry per drawing tab at most (the host
/// holds one open undo group per tab). Host-process state, like the step
/// counter; the entry is removed when the group closes, by the plugin or by
/// teardown, and replaced when a new group opens, so a new group never
/// inherits an old binding or identifier.
static OPEN_GROUPS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<u64, OpenGroup>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// Why a request cannot join the open group.
pub(crate) enum JoinBlock {
    /// No plugin group is open on this tab.
    NoGroup,
    /// A group is open, but another plugin owns it: a group stays bound to
    /// the plugin that opened it.
    ForeignGroup,
}

/// Records the group the calling plugin opened on this tab (the bound open
/// path; an unbound host path passes `None` and the first joining request
/// binds the group).
pub(crate) fn op_group_opened(plugin_id: Option<&str>, session: &HostSession<'_>) {
    let Some(identity) = session.op_open_group_identity() else {
        return;
    };
    let mut groups = OPEN_GROUPS.lock().unwrap_or_else(|e| e.into_inner());
    groups.insert(
        identity.0,
        OpenGroup {
            owner: plugin_id.map(str::to_owned),
            identity,
            step_id: None,
        },
    );
}

/// Removes the entry of this tab's group — called when the group closes,
/// by the plugin or by teardown, whether or not the closing landed a step.
pub(crate) fn op_group_closed(session: &HostSession<'_>) {
    let tab_id = session
        .op_open_group_identity()
        .map(|(tab_id, _)| tab_id)
        .unwrap_or_else(|| session.tab_id());
    OPEN_GROUPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&tab_id);
}

/// Whether the open group of this tab is bound to `plugin_id` — the
/// teardown's check before it closes a group it did not open.
pub(crate) fn op_group_owned_by(plugin_id: &str, session: &HostSession<'_>) -> bool {
    op_group_owner_matches(session, |owner| owner == plugin_id)
}

/// Read the owner without binding a host group or reviving a stale tab entry.
pub(crate) fn op_group_owner_matches(
    session: &HostSession<'_>,
    matches: impl FnOnce(&str) -> bool,
) -> bool {
    let Some(identity) = session.op_open_group_identity() else {
        return false;
    };
    let groups = OPEN_GROUPS.lock().unwrap_or_else(|e| e.into_inner());
    groups
        .get(&identity.0)
        .filter(|entry| entry.identity == identity)
        .and_then(|entry| entry.owner.as_deref())
        .is_some_and(matches)
}

/// Resolves whether `plugin_id` may join the open group on this tab: the
/// entry must exist (the live pending is the group), the owner, when the
/// opening named one, must be the calling plugin. Allocates nothing: the
/// gesture's step identifier is allocated only when a request is known to
/// apply something.
pub(crate) fn resolve_join(
    plugin_id: &str,
    session: &HostSession<'_>,
) -> Result<(), JoinBlock> {
    let Some(identity) = session.op_open_group_identity() else {
        // No live pending: any entry is a closed group's leftover.
        OPEN_GROUPS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&session.tab_id());
        return Err(JoinBlock::NoGroup);
    };
    let mut groups = OPEN_GROUPS.lock().unwrap_or_else(|e| e.into_inner());
    if groups
        .get(&identity.0)
        .is_some_and(|entry| entry.identity != identity)
    {
        // The entry names another undo record: a stale leftover of a group
        // that closed without this module seeing it — drop it.
        groups.remove(&identity.0);
    }
    let entry = groups.get_mut(&identity.0);
    match entry {
        Some(entry) if entry.owner.as_deref().is_some_and(|own| own != plugin_id) => {
            Err(JoinBlock::ForeignGroup)
        }
        Some(entry) => {
            entry.identity = identity;
            Ok(())
        }
        // A group whose opening carried no id: the first join binds it.
        None => {
            groups.insert(
                identity.0,
                OpenGroup {
                    owner: Some(plugin_id.to_owned()),
                    identity,
                    step_id: None,
                },
            );
            Ok(())
        }
    }
}

/// The step identifier the joined requests of the open group name,
/// allocated when the calling request is known to apply something; the
/// first allocation binds it to the group, later joins of the same group
/// reuse it. `None` when no plugin group is open on this tab.
pub(crate) fn allocate_join_step(session: &HostSession<'_>) -> Option<u64> {
    let identity = session.op_open_group_identity()?;
    let mut groups = OPEN_GROUPS.lock().unwrap_or_else(|e| e.into_inner());
    let entry = groups.get_mut(&identity.0)?;
    Some(*entry.step_id.get_or_insert_with(next_step_id))
}

/// The label of the tab's open group, as the pending undo record carries
/// it — the label the group's step carries when it lands.
pub(crate) fn open_group_label(session: &HostSession<'_>) -> Option<String> {
    session.op_open_group_label()
}

/// The step identifier the tab's open group has allocated, for tests: a
/// request refused in full must not use one up.
#[cfg(test)]
pub(crate) fn open_group_step_id_for_test(
    session: &HostSession<'_>,
) -> Option<Option<u64>> {
    let identity = session.op_open_group_identity()?;
    let groups = OPEN_GROUPS.lock().unwrap_or_else(|e| e.into_inner());
    groups.get(&identity.0).map(|entry| entry.step_id)
}

/// The undo plan of one write request (see [`UndoPlan`]).
pub(crate) fn undo_plan(context: &OpContext<'_, '_>, request: &OpRequest) -> UndoPlan {
    let Some(undo) = &request.undo else {
        return UndoPlan::Refuse(
            "UndoRequired",
            "a write that applies opens one undo step; send undo { label, mode: \"Auto\" }",
        );
    };
    if undo.label.trim().is_empty() {
        return UndoPlan::Refuse(
            "UndoLabelRequired",
            "the undo label is empty or blank; name the step the request opens",
        );
    }
    if !context.session.op_tab_is_active() {
        return UndoPlan::Refuse(
            "InactiveTab",
            "this write op is served on the drawing in front; this version's undo \
             cannot roll a background tab back",
        );
    }
    let group_open = context.session.op_open_group_identity().is_some();
    match undo.mode {
        ops::OpUndoMode::JoinExisting => match resolve_join(context.plugin_id, context.session) {
            Ok(()) => UndoPlan::Join,
            Err(JoinBlock::NoGroup) => UndoPlan::Refuse(
                "NoOpenGroup",
                "mode JoinExisting joins the calling plugin's open undo group; \
                 none is open on this drawing — open one with begin_undo_group, \
                 or send mode \"Auto\"",
            ),
            Err(JoinBlock::ForeignGroup) => UndoPlan::Refuse(
                "NoOpenGroup",
                "mode JoinExisting joins the calling plugin's open undo group, but the \
                 group open on this drawing is bound to another plugin; a group stays \
                 bound to the plugin that opened it",
            ),
        },
        ops::OpUndoMode::Auto if group_open => {
            // The host holds one open undo group per drawing tab and binds
            // it to the plugin that opened it: a request that lands while
            // the group is open joins it, so the gesture still lands one
            // undo step.
            match resolve_join(context.plugin_id, context.session) {
                Ok(()) => UndoPlan::Join,
                Err(JoinBlock::ForeignGroup) => UndoPlan::Refuse(
                    "UndoGroupOpen",
                    "an undo group bound to another plugin is open on this tab; close \
                     it first — a request joins only its own plugin's group",
                ),
                Err(JoinBlock::NoGroup) => unreachable!("the open group resolved above"),
            }
        }
        ops::OpUndoMode::Auto => {
            if context.session.op_undo_scope_open() {
                return UndoPlan::Refuse(
                    "UndoGroupOpen",
                    "an undo scope that is not a plugin group is open on this tab (a \
                     command's step); close it first — joining it would change what \
                     its gesture undoes",
                );
            }
            UndoPlan::Own
        }
    }
}

// ------------------------------------------------------------- item rules

/// What one item creates.
enum CreateArgs {
    /// A COGO point: the number (the host takes the next free one when none
    /// is given; a given one must be free and in the range the database
    /// stores), the position carrying the elevation (`None` elevation is
    /// the sentinel the point database stores) and the raw description.
    CogoPoint {
        number: Option<u32>,
        position: [f64; 3],
        description: Option<String>,
        /// The point's name, free in the drawing and in the request.
        name: Option<String>,
        /// An existing layer; `None` is layer "0".
        layer: Option<String>,
    },
    /// A point group: its name (unique in the drawing, the codec refuses a
    /// duplicate), its description and the member point numbers, which must
    /// exist in the drawing.
    PointGroup {
        name: String,
        description: Option<String>,
        numbers: Vec<u32>,
    },
    /// A TIN surface, named; the drawing's default style, layer "0", no
    /// definition (the empty surface's shell). The name must be free.
    TinSurface { name: String },
}

impl CreateArgs {
    fn kind_id(&self) -> &'static str {
        match self {
            CreateArgs::CogoPoint { .. } => "cogo_point",
            CreateArgs::PointGroup { .. } => "point_group",
            CreateArgs::TinSurface { .. } => "tin_surface",
        }
    }

    /// What the item claims, for the rules between the items of one
    /// request: the surface name, the group name and the point number it
    /// would create (a number another item of the request takes would fail
    /// while applying, and the request is applied as a whole).
    fn claims(&self) -> (Option<&str>, Option<&str>, Option<u32>) {
        match self {
            CreateArgs::CogoPoint { number, .. } => (None, None, *number),
            CreateArgs::PointGroup { name, .. } => (None, Some(name), None),
            CreateArgs::TinSurface { name } => (Some(name), None, None),
        }
    }
}

impl CreateArgs {
    /// The object the args create, through the host's own creation
    /// function — the same functions the host's civil commands run — and
    /// the entity additions the tab's scene must hear about (the point and
    /// the surface are entities; the point group is an object, which the
    /// host's point tools also carry only through the dirty flag and the
    /// view publish).
    fn apply(
        self,
        context: &mut OpContext<'_, '_>,
        changes: &mut Vec<(Handle, crate::scene::ChangeKind)>,
    ) -> Result<Handle, String> {
        let document = context.session.document_mut();
        match self {
            CreateArgs::CogoPoint {
                number,
                position,
                description,
                name,
                layer,
            } => {
                let handle = document::classes::aec::civil::add_cogo_point(
                    document,
                    number,
                    Vector3::new(position[0], position[1], position[2]),
                    description.as_deref(),
                    // The drawing's default style.
                    None,
                    layer.as_deref(),
                )
                .map_err(|e| e.to_string())?;
                if let Some(name) = &name {
                    document::classes::aec::civil::set_cogo_point_name(document, handle, Some(name))
                        .map_err(|e| e.to_string())?;
                }
                changes.push((handle, crate::scene::ChangeKind::Added));
                Ok(handle)
            }
            CreateArgs::PointGroup {
                name,
                description,
                numbers,
            } => document::classes::aec::civil::add_point_group(
                document,
                &name,
                description.as_deref(),
                &numbers,
            )
            .map_err(|e| e.to_string()),
            CreateArgs::TinSurface { name } => {
                let handle = document::classes::aec::civil::add_tin_surface_with_properties(
                    document,
                    &document::classes::aec::civil::SurfaceProperties {
                        name,
                        ..Default::default()
                    },
                    // No definition: the empty surface's shell, as the
                    // host's own create-without-source path serves it.
                    &[],
                    false,
                )
                .map_err(|e| e.to_string())?;
                changes.push((handle, crate::scene::ChangeKind::Added));
                Ok(handle)
            }
        }
    }
}

thread_local! {
    /// The drawing's points as one request's checks read them, decoded once
    /// for the request (see [`JudgedPoints`]).
    static JUDGED_POINTS: std::cell::RefCell<Option<(usize, std::rc::Rc<Vec<document::classes::aec::civil::CogoPoint>>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Holds the drawing's decoded points while one request's items are
/// checked: the checks read nothing else changing, and without it every
/// item decoded the whole point database again (2,000 points in requests
/// of 250 spent seconds on it). Dropped before anything is applied.
pub(crate) struct JudgedPoints;

impl JudgedPoints {
    pub(crate) fn hold(document: &document::Document) -> Self {
        let points = std::rc::Rc::new(document::classes::aec::civil::cogo_points(document));
        JUDGED_POINTS.with(|held| *held.borrow_mut() = Some((document as *const _ as usize, points)));
        JudgedPoints
    }
}

impl Drop for JudgedPoints {
    fn drop(&mut self) {
        JUDGED_POINTS.with(|held| *held.borrow_mut() = None);
    }
}

/// The drawing's points: the ones [`JudgedPoints`] holds for this drawing,
/// or decoded now.
pub(crate) fn stored_points(document: &document::Document) -> std::rc::Rc<Vec<document::classes::aec::civil::CogoPoint>> {
    JUDGED_POINTS
        .with(|held| {
            held.borrow()
                .as_ref()
                .filter(|(at, _)| *at == document as *const _ as usize)
                .map(|(_, points)| points.clone())
        })
        .unwrap_or_else(|| std::rc::Rc::new(document::classes::aec::civil::cogo_points(document)))
}

/// How many items from `start` on are valid points on one layer (0 when
/// the item at `start` is not a valid point).
fn point_run(judged: &[(u32, Result<CreateArgs, OpItemOutcome>)], start: usize) -> usize {
    let layer_of = |at: usize| match &judged[at].1 {
        Ok(CreateArgs::CogoPoint { layer, .. }) => Some(layer.clone()),
        _ => None,
    };
    let Some(first) = layer_of(start) else {
        return 0;
    };
    (start..judged.len())
        .take_while(|&at| layer_of(at).as_ref() == Some(&first))
        .count()
}

/// Makes a run of points on one layer, as [`CreateArgs::apply`] makes each
/// (the same numbers, positions, descriptions, names, layer, default style
/// and order), through the host's one-pass functions: the points first,
/// then the names of the named ones. The points made are recorded in
/// `applied` (item indexes from `first`) before the names are given, so a
/// failure in naming leaves them answered as the per-point path did.
fn apply_points(
    context: &mut OpContext<'_, '_>,
    points: Vec<CreateArgs>,
    changes: &mut Vec<(Handle, crate::scene::ChangeKind)>,
    applied: &mut Vec<(usize, &'static str, Handle)>,
    first: usize,
) -> Result<(), String> {
    let mut layer_of_run = None;
    let mut new = Vec::with_capacity(points.len());
    let mut names = Vec::with_capacity(points.len());
    for args in points {
        let CreateArgs::CogoPoint {
            number,
            position,
            description,
            name,
            layer,
        } = args
        else {
            return Err("a point run holds an item that is not a point".to_owned());
        };
        layer_of_run = layer;
        new.push((number, Vector3::new(position[0], position[1], position[2]), description));
        names.push(name);
    }
    let document = context.session.document_mut();
    let rows: Vec<(Option<u32>, Vector3, Option<&str>)> = new
        .iter()
        .map(|(number, position, description)| (*number, *position, description.as_deref()))
        .collect();
    let handles =
        document::classes::aec::civil::create::add_cogo_points(document, &rows, layer_of_run.as_deref())
            .map_err(|e| e.to_string())?;
    for (offset, handle) in handles.iter().enumerate() {
        changes.push((*handle, crate::scene::ChangeKind::Added));
        applied.push((first + offset, "cogo_point", *handle));
    }
    let named: Vec<(Handle, Option<&str>)> = handles
        .iter()
        .zip(&names)
        .filter_map(|(handle, name)| name.as_deref().map(|name| (*handle, Some(name))))
        .collect();
    document::classes::aec::civil::set_cogo_point_names(document, &named).map_err(|e| e.to_string())
}

/// The verdict on one item: validated arguments, or a per-item refusal.
/// Reads the drawing (pure — nothing runs here) for the checks the creation
/// functions would make while applying, so an item that passes validation
/// cannot fail the request's apply for its own input's sake.
fn judge_item(
    plugin_id: &str,
    document: &document::Document,
    args_json: &str,
) -> Result<CreateArgs, OpItemOutcome> {
    let parsed: Value = serde_json::from_str(args_json).map_err(arguments_refusal)?;
    let Some(map) = parsed.as_object() else {
        return Err(arguments_not_an_object());
    };
    let unknown = map
        .keys()
        .filter(|key| key.as_str() != "kind" && key.as_str() != "params")
        .map(|key| {
            field_error(
                &format!("/{key}"),
                "UnknownKey",
                "the item takes no such key (from_entity arrives with a later rung)",
            )
        })
        .take(MAX_OP_FIELD_ERRORS)
        .collect::<Vec<_>>();
    if !unknown.is_empty() {
        return Err(refused(
            "InvalidRequest",
            "create takes no item keys but \"kind\" and \"params\"",
            unknown,
        ));
    }
    let Some(kind_id) = map.get("kind").and_then(Value::as_str) else {
        return Err(refused(
            "InvalidRequest",
            "create takes {\"kind\":\"<kind id>\", \"params\":{...}} naming one registered kind",
            vec![field_error(
                "/kind",
                "InvalidKind",
                "kind must be a text name of one registered kind",
            )],
        ));
    };
    let Some(kind) = find_kind(kind_id) else {
        return Err(refused(
            "UnknownKind",
            &format!(
                "the host knows no kind named {kind_id:?}; registered kinds: {}",
                super::kinds::kind_ids().join(", ")
            ),
            Vec::new(),
        ));
    };
    // Rights before the kind's own rules: a caller without the capability
    // learns that, not the field diagnostics.
    if let Err(reason) = write_allowed(plugin_id, kind.id) {
        return Err(refused(
            "WriteNotAllowed",
            &format!(
                "plugin {plugin_id:?} may not create kind {:?}: {reason}",
                kind.id
            ),
            Vec::new(),
        ));
    }
    if !kind.writable {
        return Err(refused(
            "NotWritable",
            &format!(
                "kind {:?} is read-only in this version; the host does not create it",
                kind.id
            ),
            Vec::new(),
        ));
    }
    // The drawing's point support is read before the params are: the
    // host's point and group setters refuse (or, for a half-written root,
    // rebuild and drop) a drawing whose support does not hold, so a
    // request that would fail or lose data while it is applied is refused
    // here instead, per item. A surface needs no point support.
    if matches!(kind.id, "cogo_point" | "point_group") {
        if let Some((code, reason)) = point_support_refusal(document) {
            return Err(refused(code, &reason, Vec::new()));
        }
    }
    let Some(params) = map.get("params").and_then(Value::as_object) else {
        return Err(refused(
            "InvalidRequest",
            "create takes a params object naming the fields it sets",
            vec![field_error(
                "/params",
                "MissingField",
                "params must be a JSON object of catalog field paths",
            )],
        ));
    };
    validate_params(kind, params, document)
}

/// Why the item's arguments could not be read, with the parse category
/// named: not valid JSON (unexpected end, a syntax error with its place, a
/// number out of range), or valid JSON that is not an object. Shared with
/// the change and delete ops.
pub(crate) fn arguments_refusal(error: serde_json::Error) -> OpItemOutcome {
    use serde_json::error::Category;
    let reason = match error.classify() {
        Category::Eof => "the JSON text ends unexpectedly",
        Category::Syntax => "the JSON text has a syntax error",
        Category::Data => "a number in the JSON text is out of range",
        Category::Io => "the JSON text cannot be read",
    };
    refused(
        "InvalidRequest",
        &format!("the item's arguments are not valid JSON: {reason} ({error})"),
        Vec::new(),
    )
}

/// The refusal for arguments that are valid JSON but not an object. Shared
/// with the change and delete ops.
pub(crate) fn arguments_not_an_object() -> OpItemOutcome {
    refused(
        "InvalidRequest",
        "the item's arguments are valid JSON but not an object",
        Vec::new(),
    )
}

/// The kind's record-part field paths with their writable markings — the
/// same walk `entity.describe@1` serves for the generic record fields, so a
/// params key is classified against exactly what the catalog lists. Shared
/// with the change and delete ops.
pub(crate) fn record_fields(kind: &CivilKind) -> std::collections::BTreeMap<String, bool> {
    let mut fields = std::collections::BTreeMap::new();
    for (prefix, type_name) in kind.record_roots {
        let mut walked = Vec::new();
        crate::app::record_api::append_field_descriptions(
            type_name,
            prefix,
            Some(kind.collection),
            0,
            &mut Vec::new(),
            &mut walked,
        );
        for field in walked {
            let (Some(path), Some(writable)) =
                (field["path"].as_str(), field["writable"].as_bool())
            else {
                continue;
            };
            if path.contains('{') {
                continue;
            }
            fields.insert(path.to_owned(), writable);
        }
    }
    fields
}

/// Whether the path names a field the host assigns: a handle or an owner
/// handle. The boundary's rule names the refusal `HostAssignedField` for a
/// request that supplies such a field. Shared with the change and delete
/// ops.
pub(crate) fn is_host_assigned_path(path: &str) -> bool {
    path == "/handle"
        || path == "/owner"
        || path.ends_with("/handle")
        || path.ends_with("/owner_handle")
}

/// The point support the host's point and point-group setters read before
/// they write, as far as the document tells without writing: the settings
/// tree they take the default styles from, and the two point roots — the
/// point database node and the point-group node with the automatic group.
/// `Some` carries the code and reason an item is refused with: the setters
/// refuse a drawing whose support does not hold ("point group node has no
/// _All Points group", "drawing has a civil tree without point styles"),
/// and one rebuilds the missing half of a half-written pair, dropping the
/// points it stored — a request that would fail or lose data while it is
/// applied is refused here instead, per item. Shared with the change and
/// delete ops.
pub(crate) fn point_support_refusal(
    document: &document::Document,
) -> Option<(&'static str, String)> {
    use document::objects::ObjectType;
    let arch = |dxf: &'static str| {
        document
            .objects
            .values()
            .filter_map(move |object| match object {
                ObjectType::Civil(record) if record.dxf_name == dxf => Some(record),
                _ => None,
            })
    };
    // The settings tree. A drawing whose civil settings or classes are
    // written is refused by the setters when the point settings are not
    // readable in it; a drawing with neither written has its whole tree
    // built, and is not refused here.
    let settings = |name: &str| {
        arch("AECC_SETTINGS_NODE")
            .find(|record| record.decode().strings.first().map(String::as_str) == Some(name))
    };
    let civil_tree = arch("AECC_ROOT_SETTINGS_NODE").next().is_some()
        || arch("AECC_CLASS_NODE").next().is_some();
    let styled = settings("AeccPoints").is_some_and(|record| {
        let handles = record.decode().handles;
        handles.len() >= 2 && handles.last().copied().unwrap_or(0) != 0
    });
    if civil_tree
        && !(styled
            && settings("AeccCreatePoints").is_some()
            && arch("AECC_CLASS_NODE").any(|record| {
                record.decode().strings.first().map(String::as_str) == Some("AeccDbCogoPoint")
            }))
    {
        return Some((
            "PointSupportMissing",
            "the drawing's civil tree carries no readable point settings \
             (points settings with a point style, create-points settings, \
             COGO point class); the host's point and point-group setters \
             refuse it"
                .to_owned(),
        ));
    }
    // The two point roots stand together. One without the other is a
    // drawing the setters refuse (the group node gone beside the database:
    // no automatic group for them to read) or repair by rebuilding — a
    // fresh, empty point database that drops the points it stored.
    let database = arch("AECC_POINT_NODE").next().is_some();
    let node = arch("AECC_POINT_GROUP_NODE").next();
    if database != node.is_some() {
        let reason = if database {
            "the drawing's point-group node is missing beside the point \
             database; the host's point and point-group setters refuse the \
             drawing (\"point group node has no _All Points group\")"
        } else {
            "the drawing's point database node is missing beside the \
             point-group node; the host's setters would rebuild it empty and \
             drop the stored points, so nothing is written in this drawing"
        };
        return Some(("PointSupportMissing", reason.to_owned()));
    }
    // The node the setters rewrite the groups through must hold the
    // automatic group's record, the way their own support looks it up.
    if let Some(node) = node {
        let listed = node.decode().handles.iter().any(|handle| {
            match document.objects.get(&Handle::new(*handle)) {
                Some(ObjectType::Civil(record)) if record.dxf_name == "AECC_POINT_PG" => {
                    record
                        .decode()
                        .strings
                        .iter()
                        .any(|text| text == "AeccImpAllPointsPG")
                }
                _ => false,
            }
        });
        if !listed {
            return Some((
                "PointSupportMissing",
                "the drawing's point-group node holds no readable automatic group \
                 (_All Points); the host's point and point-group setters refuse \
                 such a drawing"
                    .to_owned(),
            ));
        }
    }
    None
}

/// The params against the kind's catalog: every key must be a field the
/// catalog lists; the create arguments are exactly the `/civil` fields
/// marked writable (a record-part field, writable or not, is not a create
/// argument in this version). Values must be in the forms `entity.get`
/// returns, and what the creation function would refuse while applying — a
/// number out of range or already used, a name in use, a member number the
/// drawing does not have — is refused here. All field errors are reported
/// together, at most [`MAX_OP_FIELD_ERRORS`] of them.
fn validate_params(
    kind: &CivilKind,
    params: &serde_json::Map<String, Value>,
    document: &document::Document,
) -> Result<CreateArgs, OpItemOutcome> {
    let record = record_fields(kind);
    let mut errors: Vec<OpFieldError> = Vec::new();
    let mut served: Vec<(&str, &Value)> = Vec::new();
    for (key, value) in params {
        // The one record field a create takes: the layer the point is on.
        if kind.id == "cogo_point" && key == "/common/layer" {
            served.push(("/common/layer", value));
            continue;
        }
        if let Some(param) = kind.civil.iter().find(|param| param.path == key) {
            if param.writable {
                served.push((param.path, value));
            } else {
                errors.push(field_error(
                    key,
                    "ReadOnlyField",
                    "the catalog marks this field read-only; the host assigns or derives it",
                ));
            }
            continue;
        }
        match record.get(key) {
            Some(writable) => {
                let (code, message) = if is_host_assigned_path(key) {
                    (
                        "HostAssignedField",
                        "the host assigns this field; it cannot be given",
                    )
                } else if *writable {
                    (
                        "NotServedByCreate",
                        "create takes the kind's /civil fields; this record field is not a \
                         create argument in this version",
                    )
                } else {
                    (
                        "ReadOnlyField",
                        "the catalog marks this field read-only; the host assigns or derives it",
                    )
                };
                errors.push(field_error(key, code, message));
            }
            None => errors.push(field_error(
                key,
                "UnknownField",
                "the kind's catalog does not list this field",
            )),
        }
    }
    let args = match kind.id {
        "cogo_point" => cogo_point_args(&mut errors, &served, document),
        "point_group" => point_group_args(&mut errors, &served, document),
        "tin_surface" => tin_surface_args(&mut errors, &served, document),
        // The registry only reaches here for a writable kind, and every
        // writable kind is named above.
        _ => unreachable!("kind {} carries no create form", kind.id),
    };
    if errors.is_empty() {
        Ok(args)
    } else {
        Err(refused(
            "InvalidParams",
            "the item's params do not fit the kind's catalog",
            errors.into_iter().take(MAX_OP_FIELD_ERRORS).collect(),
        ))
    }
}

/// The COGO point's create arguments: the number (optional; 1 to
/// 2,147,483,647 — the range the point database stores — and not a number
/// the drawing already has), the position (required; easting, northing,
/// then the elevation — a number, or `null` for the "no elevation" the
/// reads report) and the description (optional text).
fn cogo_point_args(
    errors: &mut Vec<OpFieldError>,
    served: &[(&str, &Value)],
    document: &document::Document,
) -> CreateArgs {
    const MOST_NUMBERS: u32 = i32::MAX as u32;
    let mut number = None;
    let mut position = None;
    let mut description = None;
    let mut name = None;
    let mut layer = None;
    for (path, value) in served {
        match *path {
            "/common/layer" => match value.as_str() {
                Some(text) if document.layers.contains(text) => layer = Some(text.to_owned()),
                Some(text) => errors.push(field_error(
                    path,
                    "UnknownLayer",
                    &format!("layer {text:?} does not exist"),
                )),
                None => errors.push(field_error(path, "InvalidValue", "layer must be text")),
            },
            "/civil/number" => match value.as_u64().and_then(|n| u32::try_from(n).ok()) {
                Some(n @ 1..=MOST_NUMBERS) => number = Some(n),
                _ => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "number must be a whole number from 1 to 2147483647",
                )),
            },
            "/civil/position" => match position_value(value) {
                Ok(point) => position = Some(point),
                Err(message) => errors.push(field_error(path, "InvalidValue", &message)),
            },
            // The same rules as the change op: not blank, and not a name
            // another point has.
            "/civil/name" => match value.as_str() {
                Some(text) if text.trim().is_empty() => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "a point name needs text that is not blank",
                )),
                Some(text) => {
                    let taken = stored_points(document).iter().any(|point| {
                        point
                            .name
                            .as_deref()
                            .is_some_and(|taken| taken.eq_ignore_ascii_case(text))
                    });
                    if taken {
                        errors.push(field_error(
                            path,
                            "NameInUse",
                            &format!("a point named {text:?} already exists"),
                        ));
                    } else {
                        name = Some(text.to_owned());
                    }
                }
                None => errors.push(field_error(path, "InvalidValue", "name must be text")),
            },
            "/civil/description" => match value.as_str() {
                Some(text) => description = Some(text.to_owned()),
                None => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "description must be text",
                )),
            },
            _ => unreachable!("a served cogo_point field the kind does not list"),
        }
    }
    if let Some(number) = number {
        let taken = stored_points(document)
            .iter()
            .any(|point| point.number == number);
        if taken {
            errors.push(field_error(
                "/civil/number",
                "NumberInUse",
                &format!("point number {number} already exists in the drawing's point database"),
            ));
        }
    }
    let Some(position) = position else {
        errors.push(field_error(
            "/civil/position",
            "MissingField",
            "a point needs a position",
        ));
        return CreateArgs::CogoPoint {
            number,
            position: [0.0; 3],
            description,
            name,
            layer,
        };
    };
    CreateArgs::CogoPoint {
        number,
        position,
        description,
        name,
        layer,
    }
}

/// The position as `entity.get` serves it: `[easting, northing, elevation]`
/// with the elevation a number or `null` (a point without an elevation
/// reports none). The numbers must be finite. Shared with the change op.
pub(crate) fn position_value(value: &Value) -> Result<[f64; 3], String> {
    let Some(points) = value.as_array() else {
        return Err("position must be [easting, northing, elevation or null]".to_owned());
    };
    if points.len() != 3 {
        return Err("position must carry exactly three values".to_owned());
    }
    let mut point = [0.0; 3];
    for (axis, value) in points.iter().enumerate() {
        if value.is_null() {
            if axis != 2 {
                return Err("only the elevation may be null".to_owned());
            }
            // The stored form of "no elevation".
            point[axis] = document::classes::aec::civil::NO_ELEVATION;
            continue;
        }
        let Some(coordinate) = value.as_f64().filter(|v| v.is_finite()) else {
            return Err("position values must be finite numbers".to_owned());
        };
        point[axis] = coordinate;
    }
    Ok(point)
}

/// The point group's create arguments: the name (required, not empty, and
/// no point group of the drawing carries it), the description (optional
/// text) and the member point numbers (required, at least one, each a
/// number the drawing's point database has).
fn point_group_args(
    errors: &mut Vec<OpFieldError>,
    served: &[(&str, &Value)],
    document: &document::Document,
) -> CreateArgs {
    let mut name = None;
    let mut description = None;
    let mut numbers = Vec::new();
    for (path, value) in served {
        match *path {
            "/civil/name" => match value.as_str() {
                Some(text) if !text.is_empty() => name = Some(text.to_owned()),
                Some(_) => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "name must be text that is not empty",
                )),
                None => errors.push(field_error(path, "InvalidValue", "name must be text")),
            },
            "/civil/description" => match value.as_str() {
                Some(text) => description = Some(text.to_owned()),
                None => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "description must be text",
                )),
            },
            "/civil/point_numbers" => match value.as_array() {
                Some(list) => {
                    for number in list {
                        match number.as_u64().and_then(|n| u32::try_from(n).ok()) {
                            Some(n @ 1..) => numbers.push(n),
                            _ => errors.push(field_error(
                                path,
                                "InvalidValue",
                                "every member number must be a whole number from 1",
                            )),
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
    if let Some(name) = &name {
        if point_group_names(document)
            .iter()
            .any(|taken| taken.eq_ignore_ascii_case(name))
        {
            errors.push(field_error(
                "/civil/name",
                "NameInUse",
                &format!("a point group named {name:?} already exists"),
            ));
        }
    }
    let Some(name) = name else {
        errors.push(field_error(
            "/civil/name",
            "MissingField",
            "a point group needs a name",
        ));
        return CreateArgs::PointGroup {
            name: String::new(),
            description,
            numbers,
        };
    };
    if numbers.is_empty() {
        errors.push(field_error(
            "/civil/point_numbers",
            "MissingField",
            "a point group needs at least one member number",
        ));
    } else {
        let existing: std::collections::BTreeSet<u32> =
            stored_points(document)
                .iter()
                .map(|point| point.number)
                .collect();
        for number in &numbers {
            if !existing.contains(number) {
                errors.push(field_error(
                    "/civil/point_numbers",
                    "UnknownPoint",
                    &format!(
                        "point number {number} does not exist in the drawing's point database"
                    ),
                ));
            }
        }
    }
    CreateArgs::PointGroup {
        name,
        description,
        numbers,
    }
}

/// The names of the drawing's point groups, the way the reads serve them —
/// decoded from the group records the same way the point tools match a
/// group's name (the record's first text). The automatic group is included:
/// its name the creation function also refuses to reuse. One scan of the
/// drawing's objects per item.
fn point_group_names(document: &document::Document) -> Vec<String> {
    document
        .objects
        .values()
        .filter_map(|object| match object {
            document::objects::ObjectType::Civil(record) if record.dxf_name == "AECC_POINT_PG" => {
                record
                    .decode()
                    .strings
                    .first()
                    .filter(|name| !name.is_empty())
                    .cloned()
            }
            _ => None,
        })
        .collect()
}

/// The TIN surface's create argument: its name (required, not empty, and no
/// surface of the drawing — TIN, grid or volume — carries it; the same
/// lookup the host's surface list serves, one scan per item).
fn tin_surface_args(
    errors: &mut Vec<OpFieldError>,
    served: &[(&str, &Value)],
    document: &document::Document,
) -> CreateArgs {
    let mut name = None;
    for (path, value) in served {
        if *path == "/civil/name" {
            match value.as_str() {
                Some(text) if !text.is_empty() => name = Some(text.to_owned()),
                Some(_) => errors.push(field_error(
                    path,
                    "InvalidValue",
                    "name must be text that is not empty",
                )),
                None => errors.push(field_error(path, "InvalidValue", "name must be text")),
            }
        }
    }
    if let Some(name) = &name {
        if crate::app::commands::surfaces::surfaces(document)
            .iter()
            .any(|(taken, _)| taken == name)
        {
            errors.push(field_error(
                "/civil/name",
                "NameInUse",
                &format!("a surface named {name:?} already exists"),
            ));
        }
    }
    let Some(name) = name else {
        errors.push(field_error(
            "/civil/name",
            "MissingField",
            "a surface needs a name",
        ));
        return CreateArgs::TinSurface {
            name: String::new(),
        };
    };
    CreateArgs::TinSurface { name }
}

/// The rules between the items of one request: two items cannot claim the
/// same surface name, the same group name or the same point number — the
/// second claim would fail while applying, and the request is applied as a
/// whole. The later item is refused with a field error naming the claim.
fn cross_item_rules(judged: &mut [(u32, Result<CreateArgs, OpItemOutcome>)]) {
    let mut surface_names: Vec<String> = Vec::new();
    let mut group_names: Vec<String> = Vec::new();
    let mut numbers: Vec<u32> = Vec::new();
    let mut point_names: Vec<String> = Vec::new();
    for (_, outcome) in judged.iter_mut() {
        let taken = std::mem::replace(
            outcome,
            Err(refused("InternalError", "the item did not run", Vec::new())),
        );
        let args = match taken {
            Err(refusal) => {
                *outcome = Err(refusal);
                continue;
            }
            Ok(args) => args,
        };
        let (surface, group, number) = args.claims();
        let clash = |list: &[String], name: &str| list.iter().any(|taken| taken == name);
        // Group names clash without regard to case, as the codec's
        // `add_point_group` and the drawing check above compare them.
        let group_clash =
            |list: &[String], name: &str| list.iter().any(|taken| taken.eq_ignore_ascii_case(name));
        let refusal = if let Some(name) = surface {
            clash(&surface_names, name).then(|| {
                (
                    "/civil/name",
                    format!("a surface named {name:?} is already an item of this request"),
                )
            })
        } else if let Some(name) = group {
            group_clash(&group_names, name).then(|| {
                (
                    "/civil/name",
                    format!("a point group named {name:?} is already an item of this request"),
                )
            })
        } else if let Some(number) = number.filter(|n| numbers.contains(n)) {
            Some((
                "/civil/number",
                format!("point number {number} is already an item of this request"),
            ))
        } else if let CreateArgs::CogoPoint { name: Some(name), .. } = &args {
            group_clash(&point_names, name).then(|| {
                (
                    "/civil/name",
                    format!("a point named {name:?} is already an item of this request"),
                )
            })
        } else {
            None
        };
        *outcome = match refusal {
            Some((path, message)) => Err(refused(
                "InvalidParams",
                &message,
                vec![field_error(path, "DuplicateInRequest", &message)],
            )),
            None => Ok(args),
        };
        // The item's claim is taken from here on, whether it applied or
        // was refused as a clash.
        if let Ok(args) = &*outcome {
            let (surface, group, number) = args.claims();
            if let Some(name) = surface {
                surface_names.push(name.to_owned());
            }
            if let Some(name) = group {
                group_names.push(name.to_owned());
            }
            if let Some(number) = number {
                numbers.push(number);
            }
            if let CreateArgs::CogoPoint { name: Some(name), .. } = args {
                point_names.push(name.clone());
            }
        }
    }
}

/// Gives every point item without a number its number now. The codec takes
/// the drawing's highest number plus one at the moment it creates a point,
/// so an unnumbered item applied before an item that names that very number
/// would make the later item fail while applying. Numbering them here, above
/// every number the drawing and the request's items hold, keeps a validated
/// request from failing on its own input.
fn number_unnumbered_points(
    document: &document::Document,
    judged: &mut [(u32, Result<CreateArgs, OpItemOutcome>)],
) {
    const MOST_NUMBERS: u32 = i32::MAX as u32;
    let mut next = stored_points(document)
        .iter()
        .map(|point| point.number)
        .chain(judged.iter().filter_map(|(_, outcome)| match outcome {
            Ok(CreateArgs::CogoPoint { number, .. }) => *number,
            _ => None,
        }))
        .max()
        .unwrap_or(0);
    for (_, outcome) in judged.iter_mut() {
        let Ok(CreateArgs::CogoPoint { number: number @ None, .. }) = outcome else {
            continue;
        };
        if next >= MOST_NUMBERS {
            *outcome = Err(refused(
                "InvalidParams",
                "no free point number is left above the drawing's highest one",
                vec![field_error(
                    "/civil/number",
                    "NoFreeNumber",
                    "name a free number from 1 to 2147483647",
                )],
            ));
            continue;
        }
        next += 1;
        *number = Some(next);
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
        r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
    );

    /// A session over a fresh test document, handed to `f` with the calling
    /// plugin authenticated as [`CALLER`], whose declarations hold every
    /// write capability of this version.
    fn with_capable_caller(f: impl FnOnce(&mut HostSession<'_>)) {
        let _guard = install_test_declarations(CALLER, CAPABLE_DECLARATIONS);
        let mut app = OpenCADStudio::new_for_test();
        let mut host = HostSession::new(&mut app, 0);
        f(&mut host);
    }

    /// A second caller with its own declarations, for the rule that a join
    /// names the calling plugin's own group.
    const OTHER_CALLER: &str = "test.other.plugin";

    fn context<'a, 'h>(session: &'a mut HostSession<'h>) -> OpContext<'a, 'h> {
        OpContext {
            plugin_id: CALLER,
            session,
        }
    }

    fn create_request(items: &[&str]) -> OpRequest {
        OpRequest {
            request_id: 71,
            op_id: ops::OP_CREATE.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin create".to_owned(),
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

    fn run(host: &mut HostSession<'_>, request: &OpRequest) -> OpResponse {
        let mut context = context(host);
        entity_create(&mut context, request).expect("the op serves the request")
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

    fn point_args(number: Option<u32>) -> String {
        let number = number
            .map(|n| format!(r#","/civil/number":{n}"#))
            .unwrap_or_default();
        format!(r#"{{"kind":"cogo_point","params":{{"/civil/position":[10,20,null]{number}}}}}"#)
    }

    fn group_args(name: &str, numbers: &[u32]) -> String {
        let list = numbers
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                r#"{{"kind":"point_group","params":{{"/civil/name":"{name}","#,
                r#""/civil/point_numbers":[{list}]}}}}"#
            ),
            name = name,
            list = list,
        )
    }

    fn surface_args(name: &str) -> String {
        format!(r#"{{"kind":"tin_surface","params":{{"/civil/name":"{name}"}}}}"#)
    }

    // ------------------------------------------------------------ the gate

    #[test]
    fn the_capability_gate_holds_and_refuses_declared_rights() {
        let declarations = CAPABLE_DECLARATIONS;
        let parsed = serde_json::from_str::<Value>(declarations).unwrap();
        assert_eq!(
            capability_verdict(
                Some(declarations),
                Some(&parsed),
                "entity.write.cogo_point@1"
            ),
            Ok(())
        );
        let refusal = capability_verdict(
            Some(declarations),
            Some(&parsed),
            "entity.write.alignment@1",
        )
        .unwrap_err();
        assert!(refusal.contains("entity.write.alignment@1"), "{refusal}");
        // What cannot be read is refused, fail-closed.
        assert!(capability_verdict(Some("{broken"), None, "entity.write.cogo_point@1").is_err());
        assert!(capability_verdict(None, None, "entity.write.cogo_point@1").is_err());
        // Capabilities that are not a list answer nothing.
        let not_a_list = serde_json::json!({ "capabilities": "all" });
        assert!(capability_verdict(None, Some(&not_a_list), "entity.write.cogo_point@1").is_err());
        // No capabilities key at all: the plugin declares none.
        let other = serde_json::json!({ "record_schemas": [] });
        assert!(capability_verdict(None, Some(&other), "entity.write.cogo_point@1").is_err());
    }

    #[test]
    fn an_unknown_caller_and_one_without_the_capability_are_refused() {
        with_capable_caller(|host| {
            let point = create_request(&[&point_args(None)]);
            // The authenticated id names no plugin: refused, nothing created.
            let mut context = OpContext {
                plugin_id: "test.unloaded.plugin",
                session: host,
            };
            let response = entity_create(&mut context, &point).unwrap();
            let (code, _, _) = rejection_of(&response, 0);
            assert_eq!(code, "WriteNotAllowed");
            assert_eq!(response.undo_step, None);
            assert_eq!(host.document().entities().count(), 0);
            // A loaded id whose declarations lack the capability: refused too.
            let _guard = install_test_declarations(
                "test.un capable",
                r#"{"capabilities":["entity.write.alignment@1"]}"#,
            );
            let mut context = OpContext {
                plugin_id: "test.un capable",
                session: host,
            };
            let response = entity_create(&mut context, &point).unwrap();
            let (code, _, _) = rejection_of(&response, 0);
            assert_eq!(code, "WriteNotAllowed");
            assert_eq!(host.document().entities().count(), 0);
        });
    }

    // --------------------------------------------------------- undo rules

    #[test]
    fn the_undo_rules_are_refused_per_request() {
        with_capable_caller(|host| {
            let args = surface_args("Grund");
            // No undo settings: a create that applies needs them.
            let mut request = create_request(&[&args]);
            request.undo = None;
            let response = run(host, &request);
            let (code, _, _) = rejection_of(&response, 0);
            assert_eq!(code, "UndoRequired");
            assert_eq!(response.undo_step, None);
            // An empty or blank label opens a step with no name: refused.
            for label in ["", "   "] {
                let mut request = create_request(&[&args]);
                request.undo.as_mut().unwrap().label = label.to_owned();
                let response = run(host, &request);
                let (code, message, _) = rejection_of(&response, 0);
                assert_eq!(code, "UndoLabelRequired", "label {label:?}");
                assert!(message.contains("label"), "{message}");
            }
            // Joining without an open group is refused with a reason.
            let mut request = create_request(&[&args]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = run(host, &request);
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "NoOpenGroup", "{message}");
            assert!(message.contains("none is open"), "{message}");
            assert_eq!(host.document().entities().count(), 0);
            // Best effort is refused by the registry rule, not this op:
            // the plan names create atomic.
            let mut request = create_request(&[&args]);
            request.apply = OpApply::BestEffort;
            let response = run(host, &request);
            let (code, _, _) = rejection_of(&response, 0);
            assert_eq!(code, "BestEffortNotAllowed");
            assert_eq!(host.document().entities().count(), 0);
        });
    }

    // ------------------------------------------------------ field refusals

    #[test]
    fn field_keys_outside_the_catalogs_writable_civil_fields_are_refused_per_item() {
        with_capable_caller(|host| {
            let before = host.document().entities().count();
            let response = run(
                host,
                &create_request(&[
                    // An unknown top-level item key.
                    r#"{"kind":"cogo_point","params":{},"from_entity":{"ref":"1F"}}"#,
                    // A params key the catalog does not list.
                    concat!(
                        r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"#,
                        r#""/civil/glyph":"x"}}"#,
                    ),
                    // A layer the drawing does not have.
                    r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"/common/layer":"Walls"}}"#,
                    // A name with nothing in it.
                    r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"/civil/name":"   "}}"#,
                    // A host-assigned handle path.
                    r#"{"kind":"cogo_point","params":{"/common/handle":"1F"}}"#,
                ]),
            );
            // Item 0 is the unknown top-level key; items 1 to 4 are
            // InvalidParams with the field error naming the bad key.
            assert_eq!(rejection_of(&response, 0).0, "InvalidRequest");
            for index in 1..5 {
                let (code, _, _) = rejection_of(&response, index);
                assert_eq!(code, "InvalidParams", "item {index}");
            }
            // Nothing was created and no undo step opened.
            assert_eq!(response.undo_step, None);
            assert_eq!(host.document().entities().count(), before);
            let (_, _, errors) = rejection_of(&response, 0);
            assert_eq!(errors[0].code, "UnknownKey");
            assert_eq!(errors[0].path, "/from_entity");
            let (_, _, errors) = rejection_of(&response, 1);
            assert_eq!(errors[0].code, "UnknownField");
            assert_eq!(errors[0].path, "/civil/glyph");
            let (_, _, errors) = rejection_of(&response, 2);
            assert_eq!(errors[0].code, "UnknownLayer");
            assert_eq!(errors[0].path, "/common/layer");
            let (_, _, errors) = rejection_of(&response, 3);
            assert_eq!(errors[0].code, "InvalidValue");
            assert_eq!(errors[0].path, "/civil/name");
            // The host-assigned handle carries the boundary's own code.
            let (_, _, errors) = rejection_of(&response, 4);
            assert_eq!(errors[0].code, "HostAssignedField");
            assert_eq!(errors[0].path, "/common/handle");
            assert!(
                errors[0].message.contains("assigns"),
                "{}",
                errors[0].message
            );
        });
    }

    #[test]
    fn invalid_values_and_missing_required_fields_are_refused_per_item() {
        with_capable_caller(|host| {
            let response = run(
                host,
                &create_request(&[
                    // The point number must be a whole number from 1.
                    concat!(
                        r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"#,
                        r#""/civil/number":0}}"#,
                    ),
                    // The point number stays inside the stored range: a
                    // number above 2,147,483,647 is refused here, not deep
                    // in the writer with a misleading reason.
                    concat!(
                        r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"#,
                        r#""/civil/number":2147483648}}"#,
                    ),
                    // The position carries exactly three values.
                    r#"{"kind":"cogo_point","params":{"/civil/position":[1,2]}}"#,
                    // The position's elevation is a number or null.
                    r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,"high"]}}"#,
                    // The description is text.
                    concat!(
                        r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null],"#,
                        r#""/civil/description":5}}"#,
                    ),
                    // A group needs a name and at least one member number.
                    r#"{"kind":"point_group","params":{"/civil/description":"d"}}"#,
                    // A surface needs a name.
                    r#"{"kind":"tin_surface","params":{}}"#,
                    // The group's member numbers are whole numbers from 1.
                    concat!(
                        r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                        r#""/civil/point_numbers":[3,-1]}}"#,
                    ),
                ]),
            );
            for index in 0..8 {
                let (code, _, errors) = rejection_of(&response, index);
                assert_eq!(code, "InvalidParams", "item {index}");
                assert!(!errors.is_empty(), "item {index} names its field");
            }
            assert_eq!(response.undo_step, None);
            let (_, _, errors) = rejection_of(&response, 1);
            assert_eq!(errors[0].path, "/civil/number");
            assert!(
                errors[0].message.contains("2147483647"),
                "{}",
                errors[0].message
            );
            let (_, _, errors) = rejection_of(&response, 2);
            assert_eq!(errors[0].path, "/civil/position");
            let (_, _, errors) = rejection_of(&response, 5);
            assert_eq!(errors[0].path, "/civil/name");
            assert_eq!(errors[0].code, "MissingField");
            let (_, _, errors) = rejection_of(&response, 6);
            assert_eq!(errors[0].path, "/civil/name");
            // The out-of-range number created nothing.
            assert_eq!(host.document().entities().count(), 0);
        });
    }

    /// A parse failure names its category: an unexpected end, a syntax
    /// error with its place, a number out of range, or valid JSON that is
    /// not an object.
    #[test]
    fn arguments_that_are_not_json_name_the_parse_problem() {
        with_capable_caller(|host| {
            let response = run(
                host,
                &create_request(&[
                    // Unexpected end: the object never closes.
                    r#"{"kind":"cogo_point","params":{"#,
                    // Trailing characters after the object.
                    r#"{"kind":"cogo_point","params":{}} trailing"#,
                    // A number JSON cannot carry.
                    r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,1e400]}}"#,
                    // Valid JSON, but an array, not an object.
                    r#"["kind","params"]"#,
                ]),
            );
            let messages: Vec<String> = (0..4)
                .map(|index| {
                    let (code, message, _) = rejection_of(&response, index);
                    assert_eq!(code, "InvalidRequest", "item {index}");
                    message
                })
                .collect();
            assert!(messages[0].contains("not valid JSON"), "{}", messages[0]);
            assert!(messages[0].contains("ends unexpectedly"), "{}", messages[0]);
            assert!(messages[1].contains("syntax error"), "{}", messages[1]);
            assert!(messages[1].contains("line"), "{}", messages[1]);
            assert!(messages[2].contains("out of range"), "{}", messages[2]);
            assert!(
                messages[3].contains("valid JSON but not an object"),
                "{}",
                messages[3]
            );
            assert_eq!(response.undo_step, None);
            assert_eq!(host.document().entities().count(), 0);
        });
    }

    #[test]
    fn kinds_without_a_create_form_are_refused_per_item() {
        with_capable_caller(|host| {
            let response = run(
                host,
                &create_request(&[
                    r#"{"kind":"alignment","params":{}}"#,
                    r#"{"kind":"profile","params":{}}"#,
                    r#"{"kind":"nope","params":{}}"#,
                ]),
            );
            let (code, _, _) = rejection_of(&response, 0);
            assert_eq!(code, "WriteNotAllowed", "the caller holds no such right");
            let (code, _, _) = rejection_of(&response, 1);
            assert_eq!(code, "WriteNotAllowed");
            let (code, _, _) = rejection_of(&response, 2);
            assert_eq!(code, "UnknownKind");
            assert_eq!(response.undo_step, None);
            assert_eq!(host.document().entities().count(), 0);
        });
    }

    // -------------------------------------------------- all-or-nothing

    /// The request is applied as a whole: one valid item beside a refused
    /// one applies nothing — the valid item is answered with a note that
    /// the request was refused because another item failed.
    #[test]
    fn a_request_with_one_refused_item_applies_nothing() {
        with_capable_caller(|host| {
            let before = host.document().entities().count();
            let revision = host.revision();
            let response = run(
                host,
                &create_request(&[
                    &point_args(Some(7)),
                    // The second item's surface name is empty: refused, so
                    // the point beside it is not created either.
                    &surface_args(""),
                ]),
            );
            let (code, _, _) = rejection_of(&response, 0);
            assert_eq!(code, "RequestNotApplied", "the valid item is not applied");
            let (code, _, _) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(response.undo_step, None);
            assert_eq!(host.document().entities().count(), before);
            assert_eq!(host.revision(), revision, "nothing changed");
        });
    }

    /// Two valid items are created together, inside one undo step named by
    /// the request's label.
    #[test]
    fn two_valid_items_are_created_in_one_undo_step() {
        with_capable_caller(|host| {
            let before = host.document().entities().count();
            let response = run(
                host,
                &create_request(&[&point_args(Some(3)), &surface_args("Design Ground")]),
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
            assert_eq!(step.label, "Plugin create");
            assert_eq!(summary_of(&response, 0)["kind"], "cogo_point");
            assert_eq!(summary_of(&response, 1)["kind"], "tin_surface");
            assert_eq!(
                host.document().entities().count(),
                before + 2,
                "one object per item"
            );
        });
    }

    // ------------------------------------------- things that already exist

    /// A group's member numbers must exist in the drawing: the missing
    /// number is named in the refusal, and nothing is created.
    #[test]
    fn a_group_number_the_drawing_does_not_have_is_refused() {
        with_capable_caller(|host| {
            // A real point first, so the second item's number 1 exists.
            let first = run(host, &create_request(&[&point_args(Some(1))]));
            assert!(first.undo_step.is_some(), "the point is created");
            let response = run(host, &create_request(&[&group_args("Testers", &[1, 99])]));
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "UnknownPoint");
            assert_eq!(errors[0].path, "/civil/point_numbers");
            assert!(errors[0].message.contains("99"), "{}", errors[0].message);
            assert!(
                errors[0]
                    .message
                    .contains("does not exist in the drawing's point database"),
                "{}",
                errors[0].message
            );
            assert_eq!(response.undo_step, None);
            let objects = host.document().objects.len();
            let _ = objects;
            assert!(
                !point_group_names(host.document())
                    .iter()
                    .any(|n| n == "Testers"),
                "nothing was created"
            );
        });
    }

    /// A point number the drawing already has is refused before any write.
    #[test]
    fn a_point_number_the_drawing_already_has_is_refused() {
        with_capable_caller(|host| {
            let first = run(host, &create_request(&[&point_args(Some(5))]));
            assert!(first.undo_step.is_some(), "the point is created");
            let response = run(host, &create_request(&[&point_args(Some(5))]));
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "NumberInUse");
            assert!(errors[0].message.contains("5"), "{}", errors[0].message);
            assert_eq!(response.undo_step, None);
        });
    }

    /// A surface name the drawing already carries is refused, naming the
    /// name; the same name twice in one request is refused as a clash
    /// between the items.
    #[test]
    fn a_surface_name_in_use_and_a_name_claimed_twice_are_refused() {
        with_capable_caller(|host| {
            let first = run(host, &create_request(&[&surface_args("Design Ground")]));
            assert!(first.undo_step.is_some(), "the surface is created");
            let response = run(host, &create_request(&[&surface_args("Design Ground")]));
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "NameInUse");
            assert!(
                errors[0].message.contains("Design Ground"),
                "{}",
                errors[0].message
            );
            assert_eq!(response.undo_step, None);
            // The same name twice in one request: the later item carries
            // the clash, and the whole request is refused with it — the
            // first item is answered with a note, nothing is created.
            let response = run(
                host,
                &create_request(&[&surface_args("Twin"), &surface_args("Twin")]),
            );
            let (code, _, _) = rejection_of(&response, 0);
            assert_eq!(code, "RequestNotApplied");
            let (code, _, errors) = rejection_of(&response, 1);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "DuplicateInRequest");
            assert!(errors[0].message.contains("Twin"), "{}", errors[0].message);
            assert_eq!(response.undo_step, None);
            assert!(
                !crate::app::commands::surfaces::surfaces(host.document())
                    .iter()
                    .any(|(name, _)| name == "Twin"),
                "nothing was created"
            );
        });
    }

    /// Two items of one request claiming the same point number, or the
    /// same group name, are refused: the later claim carries the clash, the
    /// whole request is refused and nothing is created.
    #[test]
    fn two_items_claiming_the_same_number_or_group_name_are_refused() {
        with_capable_caller(|host| {
            // The numbers the groups name must exist, so the drawing holds
            // two real points first.
            let points = run(
                host,
                &create_request(&[&point_args(Some(1)), &point_args(Some(2))]),
            );
            assert!(points.undo_step.is_some(), "the two points are created");
            for (first, second, path, name) in [
                (
                    point_args(Some(7)).as_str(),
                    point_args(Some(7)).as_str(),
                    "/civil/number",
                    "the number",
                ),
                (
                    group_args("Same", &[1]).as_str(),
                    group_args("Same", &[2]).as_str(),
                    "/civil/name",
                    "the group name",
                ),
            ] {
                let response = run(host, &create_request(&[first, second]));
                let (code, _, _) = rejection_of(&response, 0);
                assert_eq!(code, "RequestNotApplied", "{name}");
                let (code, _, errors) = rejection_of(&response, 1);
                assert_eq!(code, "InvalidParams", "{name}");
                assert_eq!(errors[0].code, "DuplicateInRequest", "{name}");
                assert_eq!(errors[0].path, path, "{name}");
                assert_eq!(response.undo_step, None, "{name}");
            }
            assert_eq!(
                document::classes::aec::civil::cogo_points(host.document()).len(),
                2,
                "nothing beyond the two points was created"
            );
            assert_eq!(point_group_names(host.document()).len(), 0);
        });
    }

    /// Multi-byte text is safe where the op answers it back: an undo label
    /// with `é`, `€` and an emoji rides the answer whole, and an unknown
    /// params key with the same characters comes back as a field error
    /// naming the key — never a sliced character.
    #[test]
    fn a_multi_byte_label_and_an_unknown_key_are_answered_whole() {
        with_capable_caller(|host| {
            let mut request = create_request(&[concat!(
                r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null],"#,
                r#""franz\u00f6sisch €":"x"}}"#,
            )]);
            request.undo.as_mut().unwrap().label = "Namen é € 🚀".to_owned();
            let response = run(host, &request);
            let (code, _, errors) = rejection_of(&response, 0);
            assert_eq!(code, "InvalidParams");
            assert_eq!(errors[0].code, "UnknownField");
            assert_eq!(errors[0].path, "französisch €");
            assert_eq!(
                errors[0].message,
                "the kind's catalog does not list this field"
            );
            assert_eq!(response.undo_step, None);
            // The label rides a successful request whole.
            let mut made_request = create_request(&[&point_args(None)]);
            made_request.undo.as_mut().unwrap().label = "Namen é € 🚀".to_owned();
            let made = run(host, &made_request);
            assert_eq!(
                made.undo_step.as_ref().map(|step| step.label.as_str()),
                Some("Namen é € 🚀")
            );
        });
    }

    // ---------------------------------------------------------- the creates

    #[test]
    fn a_point_is_created_on_a_layer_and_with_a_name() {
        with_capable_caller(|host| {
            host.add_layer(ocs_plugin_api::host::LayerConfig {
                name: "SURVEY".to_owned(),
                ..Default::default()
            })
            .expect("the layer");
            let response = run(
                host,
                &create_request(&[concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/position":[10,20,30],"#,
                    r#""/common/layer":"SURVEY","/civil/name":"CP1"}}"#,
                )]),
            );
            let summary = summary_of(&response, 0);
            let handle = document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            );
            let entity = host.document().get_entity(handle).expect("the point");
            assert_eq!(entity.common().layer, "SURVEY");
            let points = document::classes::aec::civil::cogo_points(host.document());
            assert!(points.iter().any(|p| p.name.as_deref() == Some("CP1")));
            // The name is taken now, whatever its case.
            let again = run(
                host,
                &create_request(&[
                    r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null],"/civil/name":"cp1"}}"#,
                ]),
            );
            let (_, _, errors) = rejection_of(&again, 0);
            assert_eq!(errors[0].code, "NameInUse");
        });
    }

    /// A plugin sends its points 256 to a request. Each request writes the
    /// point database once, not once per point, so 2,000 points stay quick
    /// however many the drawing already has; every point keeps its number,
    /// name, layer and order, and each request is one undo step.
    #[test]
    fn two_thousand_points_in_requests_of_256_are_made_in_one_pass_each() {
        with_capable_caller(|host| {
            for name in ["PTS_A", "PTS_B"] {
                host.add_layer(ocs_plugin_api::host::LayerConfig {
                    name: name.to_owned(),
                    ..Default::default()
                })
                .expect("the layer");
            }
            let mut made = Vec::new();
            for batch in 0..8u32 {
                let items: Vec<String> = (0..250u32)
                    .map(|i| {
                        let n = batch * 250 + i;
                        // Two layers taking turns in runs, and every third point named.
                        let layer = if (n / 7) % 2 == 0 { "PTS_A" } else { "PTS_B" };
                        let name = if n % 3 == 0 { format!(r#","/civil/name":"P{n}""#) } else { String::new() };
                        format!(
                            r#"{{"kind":"cogo_point","params":{{"/civil/position":[{},{},{}],"/common/layer":"{layer}"{name}}}}}"#,
                            500000.0 + f64::from(n),
                            6900000.0 + f64::from(n % 50),
                            10.0 + f64::from(n % 11),
                        )
                    })
                    .collect();
                let refs: Vec<&str> = items.iter().map(String::as_str).collect();
                let response = run(host, &create_request(&refs));
                assert!(response.undo_step.is_some(), "one undo step per request");
                for i in 0..refs.len() {
                    let summary = summary_of(&response, i);
                    made.push(document::Handle::new(
                        u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
                    ));
                }
            }
            let points = document::classes::aec::civil::cogo_points(host.document());
            assert_eq!(points.len(), 2000);
            for (n, handle) in made.iter().enumerate() {
                let n = n as u32;
                let entity = host.document().get_entity(*handle).expect("the point");
                let layer = if (n / 7) % 2 == 0 { "PTS_A" } else { "PTS_B" };
                assert_eq!(entity.common().layer, layer, "point {n}");
                let point = &points[n as usize];
                assert_eq!(point.number, n + 1, "numbers in request order");
                assert_eq!(point.position.x, 500000.0 + f64::from(n));
                let name = (n % 3 == 0).then(|| format!("P{n}"));
                assert_eq!(point.name, name, "point {n}");
            }
        });
    }

    #[test]
    fn two_points_of_one_request_cannot_share_a_name() {
        with_capable_caller(|host| {
            let response = run(
                host,
                &create_request(&[
                    r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null],"/civil/name":"CP2"}}"#,
                    r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null],"/civil/name":"cp2"}}"#,
                ]),
            );
            let (_, _, errors) = rejection_of(&response, 1);
            assert_eq!(errors[0].code, "DuplicateInRequest");
            assert_eq!(errors[0].path, "/civil/name");
        });
    }

    #[test]
    fn a_point_a_group_and_a_surface_are_created_and_answered() {
        with_capable_caller(|host| {
            // The point first: the group's member number must exist.
            let point_response = run(
                host,
                &create_request(&[concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[10,20,30],"/civil/description":"flag"}}"#,
                )]),
            );
            assert!(point_response.undo_step.is_some(), "the point is created");
            let response = run(
                host,
                &create_request(&[
                    group_args("Testers", &[7]).as_str(),
                    surface_args("Design Ground").as_str(),
                ]),
            );
            assert_eq!(response.results.len(), 2);
            for index in 0..2 {
                assert!(
                    matches!(
                        &response.results[index].outcome,
                        OpItemOutcome::Applied { .. }
                    ),
                    "item {index} applies"
                );
            }
            let step = response.undo_step.as_ref().expect("one undo step");
            assert_eq!(step.label, "Plugin create");
            let group = summary_of(&response, 0);
            assert_eq!(group["kind"], "point_group");
            assert_eq!(group["rev"], host.revision());
            let surface = summary_of(&response, 1);
            assert_eq!(surface["kind"], "tin_surface");
            let surface_handle = document::Handle::new(
                u64::from_str_radix(surface["ref"].as_str().unwrap(), 16).unwrap(),
            );
            // The point is in the database at its number and position, and
            // the entity the summary names is its record.
            let points = document::classes::aec::civil::cogo_points(host.document());
            let made = points.iter().find(|p| p.number == 7).expect("point 7");
            assert_eq!(
                (made.position.x, made.position.y, made.position.z),
                (10.0, 20.0, 30.0)
            );
            assert_eq!(made.description.as_deref(), Some("flag"));
            let point_handle = match &point_response.results[0].outcome {
                OpItemOutcome::Applied { summary_json } => {
                    let summary: Value = serde_json::from_str(summary_json).unwrap();
                    document::Handle::new(
                        u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
                    )
                }
                other => panic!("expected an applied item, got {other:?}"),
            };
            let record = match host.document().get_entity(point_handle) {
                Some(document::EntityType::Extended(extended)) => match &extended.data {
                    document::entities::ExtendedEntityData::Civil(data) => Some(data),
                    _ => None,
                },
                _ => None,
            }
            .expect("the created point's record");
            assert_eq!(record.cogo_point_number(), Some(7));
            // The second request's step numbers on: the ids increase (the
            // counter is process-wide, so a parallel test's step may sit
            // between the two).
            let again = run(host, &create_request(&[&surface_args("Second")]));
            assert!(
                again.undo_step.as_ref().unwrap().step_id > step.step_id,
                "the counter increases per step"
            );
            // The surfaces answer their names through the reads.
            let surface_name = read_path(host, surface_handle, "tin_surface", "/civil/name");
            assert_eq!(surface_name, serde_json::json!("Design Ground"));
        });
    }

    /// One `/civil` path of `handle` through the reads, the way
    /// `entity.get@1` answers it (the item carries the handle and the
    /// paths; `kind` stays the caller's label). The read is a budget read:
    /// the caller acquires its grant on the same dispatch first.
    fn read_path(host: &mut HostSession<'_>, handle: Handle, _kind: &str, path: &str) -> Value {
        let grant_id = {
            let acquire = OpRequest {
                request_id: 721,
                op_id: ops::OP_READ_GRANT.to_owned(),
                undo: None,
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#
                        .to_owned(),
                }],
            };
            let response =
                crate::plugin::ops::invoke(&mut context(host), &acquire).expect("the grant op");
            match &response.results[0].outcome {
                OpItemOutcome::Applied { summary_json } => {
                    let summary: Value = serde_json::from_str(summary_json).unwrap();
                    summary["grant_id"].as_str().expect("a grant id").to_owned()
                }
                other => panic!("expected an applied acquire, got {other:?}"),
            }
        };
        let request = OpRequest {
            request_id: 72,
            op_id: ops::OP_GET.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: serde_json::json!({
                    "handle": format!("{:X}", handle.value()),
                    "paths": [path],
                    "grant_id": grant_id,
                })
                .to_string(),
            }],
        };
        let response = crate::plugin::ops::invoke(&mut context(host), &request)
            .expect("the read serves the request");
        match &response.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                let summary: Value = serde_json::from_str(summary_json).unwrap();
                summary["values"][path].clone()
            }
            other => panic!("expected an applied read, got {other:?}"),
        }
    }

    #[test]
    fn an_all_refused_request_creates_nothing_and_opens_no_step() {
        with_capable_caller(|host| {
            let before = host.document().entities().count();
            let revision = host.revision();
            let response = run(
                host,
                &create_request(&[
                    r#"{"kind":"cogo_point","params":{"/civil/position":[1,2]}}"#,
                    r#"{"kind":"tin_surface","params":{"/civil/points":[]}}"#,
                ]),
            );
            for index in 0..2 {
                let (code, _, _) = rejection_of(&response, index);
                assert_eq!(code, "InvalidParams", "item {index}");
            }
            assert_eq!(response.undo_step, None);
            assert_eq!(host.document().entities().count(), before);
            assert_eq!(host.revision(), revision, "nothing changed");
        });
    }

    /// Every new text field survives multi-byte text: the values the plugin
    /// sends are the values the records keep and the reads answer — never a
    /// sliced character.
    #[test]
    fn text_fields_survive_multi_byte_text() {
        with_capable_caller(|host| {
            let surface_name = "Café € Straße 🚀";
            let description = "é€𝄞 — déjà vu";
            let group_name = "Gruppé € 🚧";
            // The point first: the group's member number must exist.
            let point_response = run(
                host,
                &create_request(&[concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null],"#,
                    r#""/civil/description":"é€𝄞 — déjà vu"}}"#,
                )]),
            );
            assert!(matches!(
                &point_response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            let point = summary_of(&point_response, 0);
            let response = run(
                host,
                &create_request(&[
                    group_args(group_name, &[1]).as_str(),
                    surface_args(surface_name).as_str(),
                ]),
            );
            for index in 0..2 {
                assert!(
                    matches!(
                        &response.results[index].outcome,
                        OpItemOutcome::Applied { .. }
                    ),
                    "item {index} applies: {:?}",
                    response.results[index].outcome
                );
            }
            assert!(response.undo_step.is_some());
            let group = summary_of(&response, 0);
            let group_handle = document::Handle::new(
                u64::from_str_radix(group["ref"].as_str().unwrap(), 16).unwrap(),
            );
            let surface = summary_of(&response, 1);
            let surface_handle = document::Handle::new(
                u64::from_str_radix(surface["ref"].as_str().unwrap(), 16).unwrap(),
            );
            let point_handle = document::Handle::new(
                u64::from_str_radix(point["ref"].as_str().unwrap(), 16).unwrap(),
            );
            assert_eq!(
                read_path(host, point_handle, "cogo_point", "/civil/description"),
                serde_json::json!(description)
            );
            assert_eq!(
                read_path(host, group_handle, "point_group", "/civil/name"),
                serde_json::json!(group_name)
            );
            assert_eq!(
                read_path(host, surface_handle, "tin_surface", "/civil/name"),
                serde_json::json!(surface_name)
            );
        });
    }

    /// An elevation given as `null` lands as the point database's "no
    /// elevation", which the reads report as `null` again.
    #[test]
    fn a_null_elevation_creates_a_point_without_one() {
        with_capable_caller(|host| {
            let response = run(
                host,
                &create_request(&[
                    r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#,
                ]),
            );
            let point = summary_of(&response, 0);
            let handle = document::Handle::new(
                u64::from_str_radix(point["ref"].as_str().unwrap(), 16).unwrap(),
            );
            let value = read_path(host, handle, "cogo_point", "/civil/position");
            assert_eq!(value[0], serde_json::json!(3.0));
            assert_eq!(value[1], serde_json::json!(4.0));
            assert_eq!(value[2], Value::Null);
        });
    }

    // ------------------------------------------------------------ joining

    /// The plugin's open group takes the request's creations: no second
    /// step opens while the group is held, the answer names the group's
    /// step, and the group's step lands once when the plugin ends the
    /// group.
    #[test]
    fn a_joined_create_lands_in_the_open_group() {
        with_capable_caller(|host| {
            // The point first: a group's member number must exist when the
            // group item is validated.
            let made = run(host, &create_request(&[&point_args(Some(1))]));
            assert!(made.undo_step.is_some(), "the point's own step");
            host.begin_undo_group("Grouped gesture");
            let steps_open = host.undo_stack_len();
            let mut request = create_request(&[
                group_args("Joined", &[1]).as_str(),
                surface_args("Joined Surface").as_str(),
            ]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = run(host, &request);
            for (index, result) in response.results.iter().enumerate() {
                assert!(
                    matches!(&result.outcome, OpItemOutcome::Applied { .. }),
                    "item {index} applies: {:?}",
                    result.outcome
                );
            }
            let step = response.undo_step.as_ref().expect("the group's step");
            assert_eq!(step.label, "Grouped gesture");
            assert_eq!(
                host.undo_stack_len(),
                steps_open,
                "no step opens while the group is held"
            );
            // A request with mode Auto joins the same group: one open group
            // per plugin is the host's rule.
            let auto = run(host, &create_request(&[&surface_args("Auto Joined")]));
            assert_eq!(
                auto.undo_step.as_ref().map(|s| s.step_id),
                Some(step.step_id),
                "Auto joins the open group"
            );
            host.end_undo_group();
            assert_eq!(
                host.undo_stack_len(),
                steps_open + 1,
                "the gesture lands exactly one step"
            );
            assert_eq!(named_group_like_count(host, "Joined"), 1);
        });
    }

    /// The number of records whose decoded first text is `name` — the
    /// point-group count the join test reads back.
    fn named_group_like_count(host: &HostSession<'_>, name: &str) -> usize {
        host.document()
            .objects
            .values()
            .filter_map(|object| match object {
                document::objects::ObjectType::Civil(record)
                    if record.dxf_name == "AECC_POINT_PG" =>
                {
                    record.decode().strings.first().cloned()
                }
                _ => None,
            })
            .filter(|taken| taken == name)
            .count()
    }

    /// A `JoinExisting` request without an open group is refused with
    /// `NoOpenGroup`. The group is bound to the plugin that opened it: the
    /// bound open names the owner, and another plugin's join is refused
    /// with a reason that names the binding. The entry goes when the group
    /// closes, so a new group never inherits an old binding or identifier,
    /// and a request refused in full uses up no step identifier.
    #[test]
    fn a_join_binds_the_group_to_its_plugin() {
        use ocs_plugin_api::host::HostApi as _;
        with_capable_caller(|host| {
            // Without an open group: refused with a reason, nothing created.
            let mut request = create_request(&[&point_args(Some(4))]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = run(host, &request);
            assert_eq!(rejection_of(&response, 0).0, "NoOpenGroup");
            assert_eq!(host.document().entities().count(), 0);
            assert_eq!(response.undo_step, None);
            // The bound open names the owner: the owner's join applies, a
            // different plugin's join is refused.
            host.begin_undo_group_for_plugin(CALLER, "Owner's group");
            let mut request = create_request(&[&point_args(Some(5))]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let bound = run(host, &request);
            assert!(
                matches!(
                    &bound.results[0].outcome,
                    OpItemOutcome::Applied { .. }
                ),
                "the owner's join applies: {:?}",
                bound.results[0].outcome
            );
            assert_eq!(
                bound.undo_step.as_ref().map(|s| s.label.as_str()),
                Some("Owner's group")
            );
            let _guard = install_test_declarations(
                OTHER_CALLER,
                r#"{"capabilities":["entity.write.cogo_point@1"]}"#,
            );
            let mut context = OpContext {
                plugin_id: OTHER_CALLER,
                session: host,
            };
            let mut request = create_request(&[&point_args(Some(6))]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = entity_create(&mut context, &request).unwrap();
            let (code, message, _) = rejection_of(&response, 0);
            assert_eq!(code, "NoOpenGroup", "{message}");
            assert!(message.contains("bound to another plugin"), "{message}");
            assert_eq!(response.undo_step, None);
        });
    }

    /// Teardown: a group closed by the host lands one step when the gesture
    /// changed something and is discarded when nothing did; the entry goes
    /// with it, so a join after the close is refused for having no group
    /// and a new group binds and identifies freshly.
    #[test]
    fn teardown_closes_the_open_group_and_frees_the_binding() {
        use ocs_plugin_api::host::HostApi as _;
        with_capable_caller(|host| {
            let made = run(host, &create_request(&[&point_args(Some(1))]));
            assert!(made.undo_step.is_some());
            host.begin_undo_group_for_plugin(CALLER, "Abandoned gesture");
            let steps_open = host.undo_stack_len();
            let mut request = create_request(&[&point_args(Some(2))]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = run(host, &request);
            assert!(matches!(
                &response.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ));
            assert_eq!(host.undo_stack_len(), steps_open, "nothing lands yet");
            // Teardown closes the group: its step lands.
            host.close_plugin_undo_groups(CALLER);
            assert_eq!(
                host.undo_stack_len(),
                steps_open + 1,
                "the changed group lands one step"
            );
            // The binding is gone: a join is refused for having no group,
            // and the next group binds and identifies freshly.
            let mut request = create_request(&[&point_args(Some(3))]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = run(host, &request);
            assert_eq!(rejection_of(&response, 0).0, "NoOpenGroup");
            let fresh = host.undo_stack_len();
            host.begin_undo_group_for_plugin(CALLER, "Fresh gesture");
            // A fresh group that saw nothing is discarded by the teardown,
            // and its entry went with the close.
            host.close_plugin_undo_groups(CALLER);
            assert_eq!(
                host.undo_stack_len(),
                fresh,
                "no step for the empty gesture"
            );
            let mut request = create_request(&[&point_args(Some(4))]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let response = run(host, &request);
            assert_eq!(rejection_of(&response, 0).0, "NoOpenGroup");
        });
    }

    /// A join request that is refused in full binds the group but uses up
    /// no step identifier: the next request that applies allocates the
    /// group's first one.
    #[test]
    fn a_refused_join_uses_up_no_step_identifier() {
        use ocs_plugin_api::host::HostApi as _;
        with_capable_caller(|host| {
            host.begin_undo_group_for_plugin(CALLER, "Late id");
            // A join whose items are all refused.
            let mut request = create_request(&[r#"{"kind":"cogo_point","params":{"/civil/position":[1,2]}}"#]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let refused = run(host, &request);
            assert_eq!(rejection_of(&refused, 0).0, "InvalidParams");
            assert_eq!(refused.undo_step, None);
            assert_eq!(
                crate::plugin::writes::open_group_step_id_for_test(host),
                Some(None),
                "no identifier was allocated for the refused request"
            );
            // The request that applies allocates the group's first id.
            let mut request = create_request(&[&point_args(Some(5))]);
            request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
            let applied = run(host, &request);
            assert!(applied.undo_step.is_some());
            assert!(matches!(
                crate::plugin::writes::open_group_step_id_for_test(host),
                Some(Some(_))
            ));
        });
    }
}
