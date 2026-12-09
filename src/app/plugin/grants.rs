//! The read grants (API v47, stage S03d): `entity.read_grant@1` and the
//! budget the object-data reads spend against.
//!
//! Each read op alone is bounded (scan cap, byte caps, page limits), but a
//! paging loop of many in-cap reads would still erode the boundary — the
//! plan's risk register names it. A grant bounds the reads of one
//! authenticated plugin on one document over one time window:
//!
//! - **Acquire.** The plugin runs the control op `entity.read_grant@1`
//!   ([`entity_read_grant`]) with the row, byte and window sizes it wants;
//!   the host grants at most its advertised maxima
//!   ([`ocs_plugin_api::ops::READ_GRANT_MAX_ROWS`], `..._BYTES`,
//!   `..._WINDOW_MS`, which the catalog read carries under `read_grant`).
//!   One grant serves one plugin on one document.
//! - **Consume.** Every `entity.get@1`, `entity.page@1`, `entity.list@1`,
//!   `entity.aggregate@1` and `entity.dependents@1` item names the
//!   grant's id as `grant_id` and spends the rows it examined and the
//!   answer bytes it sent. An item whose demand exceeds what is left is
//!   refused with `ReadBudgetExhausted`, naming the cap — nothing partial
//!   is answered (P18). A read that names no grant, or one the host does
//!   not hold for this caller on this document, is refused with
//!   `NoReadGrant` or `UnknownGrant` before any document data is touched.
//! - **Keep across reconnects, reset across documents.** The ledger lives
//!   on the document tab, keyed by the authenticated plugin id, so a
//!   reconnect (a new session over the same host) keeps it. Each grant
//!   stores the tab's `document_generation` it was acquired under: a
//!   replaced document invalidates the grants held for the old one.
//! - **Renew without reset.** Acquiring again while the grant's window is
//!   open returns the same grant unchanged — the consumption stays, so a
//!   plugin cannot reset its budget by asking. Only a grant acquired
//!   after the window closed starts fresh.
//!
//! The grant is never persisted and never enters the undo stack.
//! `entity.resolve@1` names no grant (the plan's schema gives it none);
//! `entity.describe@1` and `ops.catalog@1` are host metadata. Reading the
//! catalog never resets a grant. Nothing here writes document data.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ocs_plugin_api::ops::{
    self, OpItemOutcome, OpItemResult, OpRequest, OpResponse, READ_GRANT_MAX_BYTES,
    READ_GRANT_MAX_ROWS, READ_GRANT_MAX_WINDOW_MS,
};
use serde_json::Value;

/// The grants one document tab holds, by authenticated calling plugin.
/// Lives on the tab, so it survives a reconnect and dies with the tab.
#[derive(Default)]
pub(crate) struct ReadGrants {
    by_plugin: HashMap<String, Grant>,
}

/// One plugin's read budget on one document.
struct Grant {
    id: String,
    row_cap: u64,
    byte_cap: u64,
    rows_used: u64,
    bytes_used: u64,
    /// When the window closes (host monotonic clock; `expires_at_ms` is
    /// its wall-clock twin the answer reports).
    expires: Instant,
    expires_at_ms: u64,
    /// The tab's `document_generation` the grant was acquired under: a
    /// replaced document invalidates the grants held for the old one.
    generation: u64,
}

/// The process-wide grant counter: the ids tell the grants of one host run
/// apart. Like the undo step counter, an id is not stable across restarts.
fn next_grant_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_GRANT_ID: AtomicU64 = AtomicU64::new(1);
    NEXT_GRANT_ID.fetch_add(1, Ordering::Relaxed)
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or(0)
}

/// Serves a well-formed `entity.read_grant@1` request: one grant answer
/// per item (every item of a request describes the same acquire, so every
/// item is answered with the same grant).
pub(crate) fn entity_read_grant(
    context: &mut crate::plugin::ops::OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    match ops::check_registry_rules(request) {
        Ok(None) => {}
        Ok(Some(refusal)) => return Ok(refusal),
        Err(message) => return Err(message),
    }
    let (ledger, generation) = context.session.read_grant_ledger();
    let results = request
        .items
        .iter()
        .map(|item| OpItemResult {
            item_id: item.item_id,
            outcome: acquire_item(ledger, context.plugin_id, generation, &item.args_json),
        })
        .collect();
    Ok(OpResponse {
        request_id: request.request_id,
        results,
        undo_step: None,
    })
}

/// The verdict on one acquire item: the grant the host holds for this
/// caller from now on. A live grant is returned unchanged (renewal keeps
/// the consumption); an expired or replaced-document grant is reissued.
fn acquire_item(
    ledger: &mut ReadGrants,
    plugin_id: &str,
    generation: u64,
    args_json: &str,
) -> OpItemOutcome {
    let requested = match parse_request(args_json) {
        Ok(requested) => requested,
        Err(outcome) => return outcome,
    };
    let grant_id = ledger.acquire(plugin_id, requested, generation).to_owned();
    let grant = ledger
        .by_plugin
        .get(plugin_id)
        .expect("the acquire holds a grant");
    applied(serde_json::json!({
        "grant_id": grant_id,
        "row_cap": grant.row_cap,
        "byte_cap": grant.byte_cap,
        "expires_at_ms": grant.expires_at_ms,
    }))
}

/// The sizes one acquire item asks for, each an unsigned number above
/// zero. Missing or ill-formed fields are refused per item, naming the
/// field; unknown keys are refused the way every read refuses them.
fn parse_request(args_json: &str) -> Result<(u64, u64, u64), OpItemOutcome> {
    const FIELDS: [&str; 3] = ["requested_rows", "requested_bytes", "window_ms"];
    let field_error = |path: &str| ocs_plugin_api::ops::OpFieldError {
        path: ops::clip_text(path),
        code: ops::clip_text("InvalidGrantRequest"),
        message: ops::clip_text("name an unsigned number above zero"),
    };
    let refused = |message: &str, errors: Vec<ocs_plugin_api::ops::OpFieldError>| {
        OpItemOutcome::Rejected {
            code: ops::clip_text("InvalidRequest"),
            message: ops::clip_text(message),
            field_errors: errors,
        }
    };
    let parsed: Value = serde_json::from_str(args_json).map_err(|_| {
        refused(
            "the item's arguments are not a JSON object",
            Vec::new(),
        )
    })?;
    let map = parsed
        .as_object()
        .ok_or_else(|| refused("the item's arguments are not a JSON object", Vec::new()))?;
    let unknown: Vec<ocs_plugin_api::ops::OpFieldError> = map
        .keys()
        .filter(|key| !FIELDS.contains(&key.as_str()))
        .take(ops::MAX_OP_FIELD_ERRORS)
        .map(|key| {
            field_error(&format!(
                "/{key}"
            ))
        })
        .collect();
    if !unknown.is_empty() {
        return Err(refused(
            "a read grant takes no argument keys but \"requested_rows\", \
             \"requested_bytes\" and \"window_ms\"",
            unknown,
        ));
    }
    let read = |key: &str| -> Result<u64, OpItemOutcome> {
        let value = map.get(key).ok_or_else(|| {
            refused(
                "a read grant takes \"requested_rows\", \"requested_bytes\" and \"window_ms\" \
                 as unsigned numbers above zero",
                vec![field_error(&format!("/{key}"))],
            )
        })?;
        let size = value.as_u64().ok_or_else(|| {
            refused(
                "a read grant takes \"requested_rows\", \"requested_bytes\" and \"window_ms\" \
                 as unsigned numbers above zero",
                vec![field_error(&format!("/{key}"))],
            )
        })?;
        if size == 0 {
            return Err(refused(
                "a read grant takes \"requested_rows\", \"requested_bytes\" and \"window_ms\" \
                 as unsigned numbers above zero",
                vec![field_error(&format!("/{key}"))],
            ));
        }
        Ok(size)
    };
    Ok((
        read("requested_rows")?,
        read("requested_bytes")?,
        read("window_ms")?,
    ))
}

/// One applied acquire answer, under the frame's byte cap (a grant answer
/// is a handful of numbers; the cap check keeps the rule every answer
/// follows).
fn applied(summary: Value) -> OpItemOutcome {
    let text = serde_json::to_string(&summary).unwrap_or_else(|_| "{}".to_owned());
    if text.len() > ops::MAX_OP_JSON_BYTES {
        return OpItemOutcome::Rejected {
            code: ops::clip_text("AnswerTooLarge"),
            message: ops::clip_text("the grant answer is over the answer cap"),
            field_errors: Vec::new(),
        };
    }
    OpItemOutcome::Applied { summary_json: text }
}

impl ReadGrants {
    /// The id of the grant this caller holds after the acquire: the live
    /// one unchanged, or a fresh one at the requested sizes capped at the
    /// host's maxima.
    pub(crate) fn acquire(
        &mut self,
        plugin_id: &str,
        requested: (u64, u64, u64),
        generation: u64,
    ) -> &str {
        let now = Instant::now();
        let live = self.by_plugin.get(plugin_id).is_some_and(|existing| {
            existing.generation == generation && existing.expires > now
        });
        if !live {
            let (rows, bytes, window_ms) = requested;
            let window = Duration::from_millis(window_ms.min(READ_GRANT_MAX_WINDOW_MS));
            self.by_plugin.insert(
                plugin_id.to_owned(),
                Grant {
                    id: format!("OCSGR1-{}", next_grant_id()),
                    row_cap: rows.min(READ_GRANT_MAX_ROWS),
                    byte_cap: bytes.min(READ_GRANT_MAX_BYTES),
                    rows_used: 0,
                    bytes_used: 0,
                    expires: now + window,
                    expires_at_ms: epoch_ms().saturating_add(window.as_millis() as u64),
                    generation,
                },
            );
        }
        &self.by_plugin[plugin_id].id
    }

    /// What the ledger's first grant has spent, for the reads' tests
    /// (this crate's tests only — never part of the production build).
    #[cfg(test)]
    pub(crate) fn spent_of_first_for_test(&self) -> (u64, u64) {
        let grant = self.by_plugin.values().next().expect("a held grant");
        (grant.rows_used, grant.bytes_used)
    }
}

/// What one read item spends and how it names its grant: the guard the
/// read functions carry through a request. It borrows the tab's ledger
/// mutably, so a charge made for one item is visible to the next.
pub(crate) struct ReadBudget<'g> {
    plugin_id: &'g str,
    generation: u64,
    ledger: &'g mut ReadGrants,
}

impl<'g> ReadBudget<'g> {
    pub(crate) fn new(plugin_id: &'g str, generation: u64, ledger: &'g mut ReadGrants) -> Self {
        Self {
            plugin_id,
            generation,
            ledger,
        }
    }

    /// The authenticated caller the budget belongs to (what a dependents
    /// token binds and is revalidated against).
    pub(crate) fn caller(&self) -> &'g str {
        self.plugin_id
    }

    /// The tab's document generation the reads run on (what a dependents
    /// token binds; a replaced document invalidates a token made for the
    /// old one).
    pub(crate) fn document_generation(&self) -> u64 {
        self.generation
    }

    /// The grant check every object-data read item runs before it touches
    /// document data: the item must name a grant, and the host must hold
    /// it for this caller on this document, unexpired. `Err` refuses the
    /// item with the reason and nothing read.
    pub(crate) fn check(&mut self, grant_id: Option<&Value>) -> Result<String, OpItemOutcome> {
        let Some(text) = grant_id.and_then(Value::as_str) else {
            return Err(refused(
                "NoReadGrant",
                "the read names no read grant; acquire one with entity.read_grant@1 and \
                 send its id as \"grant_id\"",
                "/grant_id",
            ));
        };
        if text.is_empty() {
            return Err(refused(
                "NoReadGrant",
                "the read names no read grant; acquire one with entity.read_grant@1 and \
                 send its id as \"grant_id\"",
                "/grant_id",
            ));
        }
        {
            let Some(grant) = self.ledger.by_plugin.get(self.plugin_id) else {
                return Err(unknown_grant(text));
            };
            if grant.id != text || grant.generation != self.generation {
                return Err(unknown_grant(text));
            }
            if grant.expires <= Instant::now() {
                return Err(refused(
                    "GrantExpired",
                    &format!(
                        "the read grant {text:?} expired; acquire a new one with \
                         entity.read_grant@1"
                    ),
                    "/grant_id",
                ));
            }
        }
        Ok(text.to_owned())
    }

    /// What one applied read item spends: the rows it examined and the
    /// answer bytes it sends. `Err` refuses the item whole — nothing
    /// partial is answered past the budget (P18).
    pub(crate) fn charge(&mut self, grant_id: &str, rows: u64, bytes: u64) -> Result<(), OpItemOutcome> {
        let Some(grant) = self.ledger.by_plugin.get_mut(self.plugin_id) else {
            return Err(unknown_grant(grant_id));
        };
        if grant.id != grant_id || grant.generation != self.generation {
            return Err(unknown_grant(grant_id));
        }
        if grant.expires <= Instant::now() {
            return Err(refused(
                "GrantExpired",
                &format!(
                    "the read grant {grant_id:?} expired; acquire a new one with \
                     entity.read_grant@1"
                ),
                "/grant_id",
            ));
        }
        let rows_left = grant.row_cap.saturating_sub(grant.rows_used);
        let bytes_left = grant.byte_cap.saturating_sub(grant.bytes_used);
        if rows > rows_left || bytes > bytes_left {
            let message = if rows > rows_left {
                format!(
                    "the read examined {rows} rows, more than the {rows_left} of the grant's \
                     {} rows left; nothing is answered for it",
                    grant.row_cap
                )
            } else {
                format!(
                    "the read spends {bytes} answer bytes, more than the {bytes_left} of the \
                     grant's {} bytes left; nothing is answered for it",
                    grant.byte_cap
                )
            };
            return Err(refused("ReadBudgetExhausted", &message, "/grant_id"));
        }
        grant.rows_used += rows;
        grant.bytes_used += bytes;
        Ok(())
    }
}

fn unknown_grant(grant_id: &str) -> OpItemOutcome {
    refused(
        "UnknownGrant",
        &format!(
            "the host holds no read grant {grant_id:?} for this plugin on this document; \
             acquire one with entity.read_grant@1"
        ),
        "/grant_id",
    )
}

/// One rejected item naming the grant argument, with the reason.
fn refused(code: &str, message: &str, path: &str) -> OpItemOutcome {
    OpItemOutcome::Rejected {
        code: ops::clip_text(code),
        message: ops::clip_text(message),
        field_errors: vec![ocs_plugin_api::ops::OpFieldError {
            path: ops::clip_text(path),
            code: ops::clip_text(code),
            message: ops::clip_text(message),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocs_plugin_api::ops::OpItemOutcome;

    /// The ledger of one test caller on generation 0.
    struct Harness {
        ledger: ReadGrants,
        plugin: &'static str,
        id: String,
    }

    impl Harness {
        fn granted(rows: u64, bytes: u64) -> Self {
            let mut ledger = ReadGrants::default();
            let id = ledger
                .acquire(
                    "test.grants.plugin",
                    (rows, bytes, READ_GRANT_MAX_WINDOW_MS),
                    0,
                )
                .to_owned();
            Self {
                ledger,
                plugin: "test.grants.plugin",
                id,
            }
        }

        fn budget(&mut self) -> ReadBudget<'_> {
            ReadBudget::new(self.plugin, 0, &mut self.ledger)
        }

        fn grant_id(&self) -> String {
            self.id.clone()
        }

        fn used(&self) -> (u64, u64) {
            self.ledger.spent_of_first_for_test()
        }
    }

    fn summary_of(outcome: &OpItemOutcome) -> Value {
        let OpItemOutcome::Applied { summary_json } = outcome else {
            panic!("expected an applied item, got {outcome:?}");
        };
        serde_json::from_str(summary_json).expect("summary JSON")
    }

    fn code_of(outcome: &OpItemOutcome) -> String {
        let OpItemOutcome::Rejected { code, message, .. } = outcome else {
            panic!("expected a refused item, got {outcome:?}");
        };
        assert!(!message.is_empty(), "the refusal names a reason");
        code.clone()
    }

    #[test]
    fn an_acquire_answers_the_grant_at_the_host_maxima() {
        let mut ledger = ReadGrants::default();
        let outcome = acquire_item(
            &mut ledger,
            "test.grants.plugin",
            0,
            r#"{"requested_rows":10,"requested_bytes":20,"window_ms":30}"#,
        );
        let summary = summary_of(&outcome);
        let grant = &ledger.by_plugin["test.grants.plugin"];
        assert_eq!(summary["grant_id"], grant.id.as_str());
        assert_eq!(summary["row_cap"], 10);
        assert_eq!(summary["byte_cap"], 20);
        assert_eq!(summary["expires_at_ms"], grant.expires_at_ms);
        assert!(summary["expires_at_ms"].as_u64().unwrap() > 0);
        // A request above the maxima is granted at the maxima.
        let outcome = acquire_item(
            &mut ledger,
            "test.other.plugin",
            0,
            r#"{"requested_rows":18446744073709551615,"requested_bytes":18446744073709551615,"window_ms":18446744073709551615}"#,
        );
        let summary = summary_of(&outcome);
        assert_eq!(summary["row_cap"], READ_GRANT_MAX_ROWS);
        assert_eq!(summary["byte_cap"], READ_GRANT_MAX_BYTES);
        // The window is capped at the host's maximum too, so the expiry it
        // reports sits within one window of now.
        let now_ms = epoch_ms();
        let expires = summary["expires_at_ms"].as_u64().unwrap();
        assert!(
            expires > now_ms
                && expires <= now_ms + READ_GRANT_MAX_WINDOW_MS,
            "the capped window expires within one window: {expires} against {now_ms}"
        );
        assert_eq!(outcome_check(&outcome), Ok(()));
    }

    fn outcome_check(outcome: &OpItemOutcome) -> Result<(), ()> {
        match outcome {
            OpItemOutcome::Applied { .. } => Ok(()),
            OpItemOutcome::Rejected { .. } => Err(()),
        }
    }

    /// An ill-formed acquire: not an object, a missing field, a zero or
    /// text size, or an unknown key — refused per item, naming the field.
    #[test]
    fn an_acquire_outside_its_shape_is_refused_per_item() {
        let mut ledger = ReadGrants::default();
        for args in [
            "{}",
            "not json",
            "[1,2,3]",
            r#"{"requested_rows":10,"requested_bytes":20}"#,
            r#"{"requested_rows":0,"requested_bytes":20,"window_ms":30}"#,
            r#"{"requested_rows":10,"requested_bytes":0,"window_ms":30}"#,
            r#"{"requested_rows":10,"requested_bytes":20,"window_ms":0}"#,
            r#"{"requested_rows":"10","requested_bytes":20,"window_ms":30}"#,
            r#"{"requested_rows":10,"requested_bytes":20,"window_ms":30,"grant_id":"x"}"#,
        ] {
            let outcome =
                acquire_item(&mut ledger, "test.grants.plugin", 0, args);
            assert_eq!(code_of(&outcome), "InvalidRequest", "{args}");
            let OpItemOutcome::Rejected { field_errors, .. } = &outcome else {
                panic!("a refusal carries field errors");
            };
            assert!(
                field_errors
                    .iter()
                    .all(|error| error.code == "InvalidGrantRequest"),
                "{args}: {field_errors:?}"
            );
        }
        assert!(
            ledger.by_plugin.is_empty(),
            "no refused acquire made a grant"
        );
    }

    /// The budget: each read's charge is visible to the next; an item past
    /// what is left is refused with `ReadBudgetExhausted`, naming the cap,
    /// and consumes nothing.
    #[test]
    fn the_budget_charges_every_read_and_refuses_the_one_past_its_cap() {
        let mut harness = Harness::granted(30, 1000);
        let id = harness.grant_id();
        {
            let mut budget = harness.budget();
            assert_eq!(budget.check(Some(&serde_json::json!(id))), Ok(id.clone()));
            budget.charge(&id, 10, 400).expect("within the grant");
        }
        assert_eq!(harness.used(), (10, 400));
        {
            let mut budget = harness.budget();
            budget.charge(&id, 10, 400).expect("within the grant");
            // The next item would pass the row cap: refused whole, and the
            // refused charge is not taken.
            let outcome = budget.charge(&id, 20, 100).unwrap_err();
            assert_eq!(code_of(&outcome), "ReadBudgetExhausted");
            assert!(outcome_message(&outcome).contains("rows"), "{outcome:?}");
        }
        assert_eq!(harness.used(), (20, 800));
        {
            let mut budget = harness.budget();
            let outcome = budget.charge(&id, 1, 300).unwrap_err();
            assert_eq!(code_of(&outcome), "ReadBudgetExhausted");
            assert!(outcome_message(&outcome).contains("bytes"), "{outcome:?}");
        }
        assert_eq!(harness.used(), (20, 800), "a refused charge consumes nothing");
    }

    fn outcome_message(outcome: &OpItemOutcome) -> String {
        let OpItemOutcome::Rejected { message, .. } = outcome else {
            panic!("expected a refusal");
        };
        message.clone()
    }

    /// A check with no grant named, an unknown id, or another caller's
    /// grant is refused before anything is read.
    #[test]
    fn a_read_without_its_own_live_grant_is_refused() {
        let mut harness = Harness::granted(30, 1000);
        let id = harness.grant_id();
        for (named, code) in [
            (None, "NoReadGrant"),
            (Some(serde_json::json!("")), "NoReadGrant"),
            (Some(serde_json::json!(7)), "NoReadGrant"),
            (Some(serde_json::json!("OCSGR1-999")), "UnknownGrant"),
        ] {
            let mut budget = harness.budget();
            let outcome = budget.check(named.as_ref()).unwrap_err();
            assert_eq!(code_of(&outcome), code, "{named:?}");
        }
        // Another caller's grant is unknown to this caller.
        harness.ledger.acquire("test.other.plugin", (10, 10, 60_000), 0);
        let mut budget = ReadBudget::new("test.other.plugin", 0, &mut harness.ledger);
        let outcome = budget.check(Some(&serde_json::json!(id))).unwrap_err();
        assert_eq!(code_of(&outcome), "UnknownGrant");
        // A grant of a replaced document (another generation) is unknown.
        let mut budget = ReadBudget::new("test.grants.plugin", 1, &mut harness.ledger);
        let outcome = budget.check(Some(&serde_json::json!(id))).unwrap_err();
        assert_eq!(code_of(&outcome), "UnknownGrant");
    }

    /// Renewing a live grant returns it unchanged, with its consumption;
    /// a window that has closed issues a fresh grant with a fresh budget.
    #[test]
    fn renewing_keeps_the_consumption_and_a_closed_window_starts_fresh() {
        let mut ledger = ReadGrants::default();
        let first = acquire_item(
            &mut ledger,
            "test.grants.plugin",
            0,
            r#"{"requested_rows":100,"requested_bytes":1000,"window_ms":3600000}"#,
        );
        let first = summary_of(&first);
        {
            let mut budget = ReadBudget::new("test.grants.plugin", 0, &mut ledger);
            budget
                .charge(first["grant_id"].as_str().unwrap(), 40, 500)
                .expect("within the grant");
        }
        // Renewal inside the window: the same grant, the consumption kept.
        let renewed = acquire_item(
            &mut ledger,
            "test.grants.plugin",
            0,
            r#"{"requested_rows":100,"requested_bytes":1000,"window_ms":3600000}"#,
        );
        let renewed = summary_of(&renewed);
        assert_eq!(renewed["grant_id"], first["grant_id"]);
        assert_eq!(renewed["row_cap"], first["row_cap"]);
        assert_eq!(renewed["expires_at_ms"], first["expires_at_ms"]);
        let grant = &ledger.by_plugin["test.grants.plugin"];
        assert_eq!(grant.rows_used, 40, "the consumption is not reset");
        assert_eq!(grant.bytes_used, 500);
        // A window that has closed: the next acquire starts fresh.
        let grant = ledger
            .by_plugin
            .get_mut("test.grants.plugin")
            .expect("the held grant");
        grant.expires = Instant::now() - Duration::from_millis(1);
        let fresh = acquire_item(
            &mut ledger,
            "test.grants.plugin",
            0,
            r#"{"requested_rows":100,"requested_bytes":1000,"window_ms":3600000}"#,
        );
        let fresh = summary_of(&fresh);
        assert_ne!(fresh["grant_id"], first["grant_id"], "a new grant id");
        let grant = &ledger.by_plugin["test.grants.plugin"];
        assert_eq!((grant.rows_used, grant.bytes_used), (0, 0));
        // The expired grant is refused, and reissue resets the budget only
        // because the window closed.
        let mut budget = ReadBudget::new("test.grants.plugin", 0, &mut ledger);
        let outcome = budget
            .check(Some(&serde_json::json!(first["grant_id"].clone())))
            .unwrap_err();
        assert_eq!(code_of(&outcome), "UnknownGrant", "the old id is gone");
        let outcome = budget
            .check(Some(&serde_json::json!(fresh["grant_id"].clone())))
            .expect("the fresh grant checks");
        budget.charge(&outcome, 100, 1000).expect("a fresh budget");
    }

    /// A grant acquired for a replaced document does not serve reads on
    /// the new one, and a fresh acquire on the new generation starts at
    /// zero.
    #[test]
    fn a_replaced_document_invalidates_the_grants_of_the_old_one() {
        let mut ledger = ReadGrants::default();
        let old = summary_of(&acquire_item(
            &mut ledger,
            "test.grants.plugin",
            3,
            r#"{"requested_rows":100,"requested_bytes":1000,"window_ms":3600000}"#,
        ));
        let id = old["grant_id"].as_str().unwrap().to_owned();
        let mut budget = ReadBudget::new("test.grants.plugin", 4, &mut ledger);
        assert_eq!(code_of(&budget.check(Some(&serde_json::json!(id))).unwrap_err()), "UnknownGrant");
        // The same generation still checks and charges.
        let mut budget = ReadBudget::new("test.grants.plugin", 3, &mut ledger);
        let checked = budget
            .check(Some(&serde_json::json!(id)))
            .expect("the live generation");
        budget.charge(&checked, 10, 10).expect("within the grant");
    }
}
