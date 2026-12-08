//! The host's registry of the record schemas plugins declare (API v47).
//!
//! A plugin may declare a JSON Schema for each record app its manifest names;
//! the declarations ride `PluginProcess::declarations()`, are parsed once at
//! spawn, and are looked up through `PluginManager::record_schema`. The host
//! runs plugin writes of such a record through [`check_plugin_record_write`]
//! before it is stored — on every path that writes application records on
//! entities: the record write, a single entity add, a single entity replace
//! and the batched replaces (`ocs_plugin_api::ipc::server`). XRecords under
//! dictionary paths carry no application name, so no schema applies to them
//! and they are not gated. An app without a declared schema is not gated and
//! behaves as before.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use ocs_base::schema_validation::compile_validator;
use serde_json::Value;

use ocs_plugin_api::process::{RecordSchemaLookup, RecordSchemaRef};

/// Most nodes one declared schema may have.
const MAX_SCHEMA_NODES: usize = 10_000;
/// Deepest nesting one declared schema may have (the root is level 1).
const MAX_SCHEMA_DEPTH: usize = 32;
/// Most characters of one `pattern` keyword in a declared schema.
const MAX_SCHEMA_PATTERN_CHARS: usize = 256;
/// Most field errors reported for one refused record.
const MAX_FIELD_ERRORS: usize = 64;
/// Most values one record's JSON form may carry; a larger record is refused
/// before validation.
const MAX_RECORD_VALUES: usize = 4_096;
/// Most compiled validators kept across reloads; the cache is cleared when
/// it grows past this, which bounds its memory.
const MAX_CACHED_VALIDATORS: usize = 4_096;

/// Checks a plugin's write of an application record against the schema its
/// app has, before the record is stored. `Ok` lets the write through.
///
/// Two refusals:
/// - the calling plugin is not the plugin that declared the schema (another
///   plugin may not write a record the declaring plugin owns);
/// - the record does not match the declared schema: up to 64 field
///   errors, each with its JSON path inside the record form.
///
/// No declared schema for the app (or an empty registry) lets every write
/// through. Declarations the host cannot read refuse the write (the gate is
/// fail-closed), as does a schema outside the bounded limits or a conflict
/// of two plugins declaring the same app.
pub(crate) fn check_plugin_record_write(
    app: &crate::app::OpenCADStudio,
    caller_plugin_id: &str,
    app_name: &str,
    record_json: &Value,
) -> Result<(), String> {
    // The declared schemas live in the process-global plugin manager, reached
    // through `with_manager` — the same accessor the dispatch path nests
    // (its RefCell store allows nested immutable borrows). The lookup returns
    // borrowed data, so the gate runs inside the borrow and clones nothing.
    // `app` is kept in the signature for the host-provided field catalog that
    // joins this gate in a later stage.
    let _ = app;
    crate::plugin::external::with_manager(|manager| {
        check_declaration(
            app_name,
            caller_plugin_id,
            manager.record_schema(app_name),
            record_json,
        )
    })
}

/// The gate over one looked-up declaration (pure, so tests drive it without a
/// plugin process).
fn check_declaration(
    app_name: &str,
    caller_plugin_id: &str,
    lookup: RecordSchemaLookup<'_>,
    record_json: &Value,
) -> Result<(), String> {
    let found = match lookup {
        RecordSchemaLookup::Undeclared => {
            // No declared schema for the app: the write is not gated.
            return Ok(());
        }
        RecordSchemaLookup::Unreadable { plugin_id, reason } => {
            return Err(format!(
                "record app {app_name:?}: plugin {plugin_id}'s declarations cannot be read \
                 ({reason}); the write is refused"
            ));
        }
        RecordSchemaLookup::Conflicted { first, second } => {
            return Err(format!(
                "record app {app_name:?}: plugins {first:?} and {second:?} both declared a \
                 schema for it; the conflict refuses the write"
            ));
        }
        RecordSchemaLookup::Declared(found) => found,
    };
    if found.owner_plugin_id != caller_plugin_id {
        return Err(format!(
            "record app {app_name:?} belongs to plugin {:?}; plugin {caller_plugin_id:?} may \
             not write it",
            found.owner_plugin_id
        ));
    }
    record_within_bounds(record_json)?;
    let validator = compiled_validator(&found, app_name)?;
    collect_field_errors(app_name, &validator, record_json)
}

/// Whether one `pattern` needs a backtracking matcher: it uses look-around
/// (`(?=`, `(?!`, `(?<=`, `(?<!`), a back-reference (`\1` to `\9`), or the
/// inline group forms `(?P<` and `(?&`. A backtracking engine can take
/// exponential time on such a pattern even within the length cap, and the
/// record's strings are bounded only by the transport, so the gate treats
/// such a pattern as an invalid schema. A plain text scan: refusing one of
/// these forms is safe whatever the engine does with the rest.
fn pattern_needs_backtracking(pattern: &str) -> Option<&'static str> {
    let bytes = pattern.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if index + 1 < bytes.len() => {
                let next = bytes[index + 1];
                // `\0` is a NUL escape, `\1` to `\9` are back-references. An
                // escaped backslash (`\\`) is skipped whole, so `\\1` stays a
                // literal.
                if next.is_ascii_digit() && next != b'0' {
                    return Some("a back-reference");
                }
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

/// The bounded-schema check, run on a schema before it is compiled: at most
/// [`MAX_SCHEMA_NODES`] nodes, at most [`MAX_SCHEMA_DEPTH`] deep, no `$ref`,
/// `$dynamicRef` or `$recursiveRef` keyword, and every `pattern` at most
/// [`MAX_SCHEMA_PATTERN_CHARS`] characters and free of the forms that need
/// backtracking. A schema outside the limits is an invalid schema — the
/// write is refused (the gate is fail-closed). The declared-command
/// registry reuses it for a command's `input_schema`, so both declarations
/// sit within the same limits.
pub(crate) fn schema_within_limits(schema: &Value) -> Result<(), String> {
    fn walk(value: &Value, depth: usize, nodes: &mut usize) -> Result<(), String> {
        *nodes += 1;
        if *nodes > MAX_SCHEMA_NODES {
            return Err(format!("the schema has more than {MAX_SCHEMA_NODES} nodes"));
        }
        if depth > MAX_SCHEMA_DEPTH {
            return Err(format!(
                "the schema is nested deeper than {MAX_SCHEMA_DEPTH} levels"
            ));
        }
        match value {
            Value::Object(entries) => {
                for (key, child) in entries {
                    if matches!(key.as_str(), "$ref" | "$dynamicRef" | "$recursiveRef") {
                        return Err(format!(
                            "the schema uses {key}, which the record-write gate does not follow"
                        ));
                    }
                    if key == "pattern" {
                        if let Value::String(pattern) = child {
                            if pattern.chars().count() > MAX_SCHEMA_PATTERN_CHARS {
                                return Err(format!(
                                    "a schema pattern is longer than \
                                     {MAX_SCHEMA_PATTERN_CHARS} characters"
                                ));
                            }
                            if let Some(what) = pattern_needs_backtracking(pattern) {
                                return Err(format!(
                                    "a schema pattern uses {what}, which needs backtracking; \
                                     the record-write gate refuses it"
                                ));
                            }
                        }
                    }
                    walk(child, depth + 1, nodes)?;
                }
                Ok(())
            }
            Value::Array(items) => {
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

/// Bounds the record before it is validated: at most
/// [`MAX_RECORD_VALUES`] values. Counted with an explicit stack, so the
/// check itself recurses for no value. The root array is the record form
/// itself, not one of its values; its contents are what is counted.
fn record_within_bounds(record_json: &Value) -> Result<(), String> {
    let mut stack: Vec<&Value> = Vec::new();
    match record_json {
        Value::Array(items) => stack.extend(items.iter()),
        Value::Object(entries) => stack.extend(entries.values()),
        _ => {}
    }
    let mut count = 0usize;
    while let Some(value) = stack.pop() {
        count += 1;
        if count > MAX_RECORD_VALUES {
            return Err(format!(
                "the record has more than {MAX_RECORD_VALUES} values"
            ));
        }
        match value {
            Value::Array(items) => stack.extend(items.iter()),
            Value::Object(entries) => stack.extend(entries.values()),
            _ => {}
        }
    }
    Ok(())
}

/// The compiled validators of declared schemas, keyed by (process identity,
/// app name, schema version). A process's parsed declarations are immutable
/// and its identity is never reused, so an entry always matches the schema it
/// was compiled from, and a reloaded plugin — a new identity — is never
/// served its predecessor's validator. Keys of unloaded processes are never
/// hit again; the map is cleared when it grows past
/// [`MAX_CACHED_VALIDATORS`], which bounds the memory of many reloads.
/// The compiled-validator cache: (process identity, app name, schema
/// version) → the validator compiled from that declaration.
type CompiledValidators = HashMap<(u64, String, u32), Arc<jsonschema::Validator>>;

fn compiled_validator(
    found: &RecordSchemaRef<'_>,
    app_name: &str,
) -> Result<Arc<jsonschema::Validator>, String> {
    static VALIDATORS: OnceLock<Mutex<CompiledValidators>> = OnceLock::new();
    let cache = VALIDATORS.get_or_init(Default::default);
    let key = (
        found.process_serial,
        app_name.to_owned(),
        found.schema_version,
    );
    {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(validator) = cache.get(&key) {
            return Ok(Arc::clone(validator));
        }
    }
    // Checked on the schema before it is compiled, once per distinct
    // declaration: a schema outside the limits never reaches a validator and
    // never enters the cache, so it refuses every write.
    schema_within_limits(found.schema)?;
    let validator = Arc::new(compile_validator(found.schema)?);
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= MAX_CACHED_VALIDATORS {
        cache.clear();
    }
    cache.insert(key, Arc::clone(&validator));
    Ok(validator)
}

/// Validates `record_json` against a compiled validator, reporting at most
/// [`MAX_FIELD_ERRORS`] field errors. Each error is the path inside the
/// record form and the validator's message.
fn collect_field_errors(
    app_name: &str,
    validator: &jsonschema::Validator,
    record_json: &Value,
) -> Result<(), String> {
    let mut field_errors: Vec<String> = Vec::new();
    let mut truncated = false;
    for error in validator.iter_errors(record_json) {
        if field_errors.len() == MAX_FIELD_ERRORS {
            truncated = true;
            break;
        }
        field_errors.push(format!("{}: {error}", field_path(&error)));
    }
    if field_errors.is_empty() {
        return Ok(());
    }
    let more = if truncated {
        " (further errors not shown)"
    } else {
        ""
    };
    Err(format!(
        "the record for {app_name:?} does not match its declared schema: {}{more}",
        field_errors.join("; ")
    ))
}

/// One field error's path inside the record form. `error.instance_path()`
/// reads as a JSON pointer with its leading slash (`/0`, `/1/name`); the
/// root of the record form is written as `/`.
fn field_path(error: &jsonschema::ValidationError<'_>) -> String {
    let path = error.instance_path();
    if path.is_empty() {
        "/".to_owned()
    } else {
        path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Every test holds a distinct fake process serial: the compiled-validator
    // cache is process-global and tests run in parallel, so colliding keys
    // would serve one test's schema to another.
    fn declared<'a>(
        owner: &'a str,
        version: u32,
        schema: &'a Value,
        serial: u64,
    ) -> RecordSchemaLookup<'a> {
        RecordSchemaLookup::Declared(RecordSchemaRef {
            owner_plugin_id: owner,
            schema_version: version,
            schema,
            process_serial: serial,
        })
    }

    fn nested(depth: usize) -> Value {
        // `items` holds the subschema directly, so each wrapper adds exactly
        // one level of depth.
        let mut schema = json!({ "type": "string" });
        for _ in 0..depth {
            schema = json!({ "items": schema });
        }
        schema
    }

    #[test]
    fn a_schema_within_the_limits_passes_the_bounds_check() {
        assert!(schema_within_limits(&json!({
            "type": "array",
            "items": { "type": "string", "pattern": "a" },
        }))
        .is_ok());
        // Exactly at both caps. Every JSON value counts as a node and towards
        // the depth (scalars included), so the deepest node of `nested(d)`
        // sits at depth d + 2.
        assert!(schema_within_limits(&nested(30)).is_ok(), "32 levels");
        let at_node_cap = Value::Array(vec![Value::Null; MAX_SCHEMA_NODES - 1]);
        assert!(schema_within_limits(&at_node_cap).is_ok(), "10,000 nodes");
    }

    #[test]
    fn a_schema_outside_a_limit_names_the_limit() {
        let too_deep = schema_within_limits(&nested(31)).unwrap_err();
        assert!(too_deep.contains("32"), "{too_deep}");
        let too_many =
            schema_within_limits(&Value::Array(vec![Value::Null; MAX_SCHEMA_NODES])).unwrap_err();
        assert!(
            too_many.contains("10,000") || too_many.contains("10000"),
            "{too_many}"
        );
        for keyword in ["$ref", "$dynamicRef", "$recursiveRef"] {
            let refusal =
                schema_within_limits(&json!({ "properties": { "a": { (keyword): "#" } } }))
                    .unwrap_err();
            assert!(refusal.contains(keyword), "{keyword}: {refusal}");
        }
        let long_pattern = "a".repeat(MAX_SCHEMA_PATTERN_CHARS + 1);
        let refusal = schema_within_limits(&json!({ "pattern": long_pattern })).unwrap_err();
        assert!(refusal.contains("256"), "{refusal}");
        // Just within the cap passes.
        assert!(
            schema_within_limits(&json!({ "pattern": "a".repeat(MAX_SCHEMA_PATTERN_CHARS) }))
                .is_ok()
        );
    }

    #[test]
    fn a_record_over_the_value_cap_is_refused_before_validation() {
        let schema = json!({ "type": "array", "items": { "type": "string" } });
        let lookup = |record: &Value| {
            check_declaration(
                "DEMO",
                "owner.plugin",
                declared("owner.plugin", 1, &schema, 7),
                record,
            )
        };
        // Exactly at the cap is fine.
        let at_cap = Value::Array(vec![json!("a"); MAX_RECORD_VALUES]);
        assert!(lookup(&at_cap).is_ok());
        // One over the cap is refused, naming it.
        let over = Value::Array(vec![json!("a"); MAX_RECORD_VALUES + 1]);
        let refusal = lookup(&over).unwrap_err();
        assert!(
            refusal.contains("4,096") || refusal.contains("4096"),
            "{refusal}"
        );
    }

    #[test]
    fn field_errors_carry_their_path_in_the_record_form() {
        let validator =
            compile_validator(&json!({ "type": "array", "items": { "type": "string" } })).unwrap();
        assert!(collect_field_errors("DEMO", &validator, &json!(["a", "b"])).is_ok());
        let refusal =
            collect_field_errors("DEMO", &validator, &json!(["ok", 1, "ok", 2])).unwrap_err();
        assert!(refusal.contains("DEMO"), "{refusal}");
        assert!(refusal.contains("/1"), "{refusal}");
        assert!(refusal.contains("/3"), "{refusal}");
        // An error at the root of the record form is reported as `/`.
        let root = compile_validator(&json!({ "type": "string" })).unwrap();
        let refusal = collect_field_errors("DEMO", &root, &json!(5)).unwrap_err();
        assert!(refusal.contains("/: "), "{refusal}");
    }

    #[test]
    fn field_errors_are_bounded() {
        let validator =
            compile_validator(&json!({ "type": "array", "items": { "type": "string" } })).unwrap();
        let instance = Value::Array(vec![json!(0); MAX_FIELD_ERRORS + 10]);
        let refusal = collect_field_errors("DEMO", &validator, &instance).unwrap_err();
        assert!(refusal.contains("further errors not shown"), "{refusal}");
        assert_eq!(refusal.matches("/").count(), MAX_FIELD_ERRORS);
    }

    #[test]
    fn a_write_without_a_declared_schema_is_not_gated() {
        assert!(check_declaration(
            "DEMO",
            "any.plugin",
            RecordSchemaLookup::Undeclared,
            &json!([1, 2])
        )
        .is_ok());
    }

    #[test]
    fn unreadable_declarations_refuse_the_write() {
        let refusal = check_declaration(
            "DEMO",
            "owner.plugin",
            RecordSchemaLookup::Unreadable {
                plugin_id: "test.schema.bad",
                reason: "the declarations text is not valid JSON".to_owned(),
            },
            &json!(["valid"]),
        )
        .unwrap_err();
        assert!(refusal.contains("DEMO"), "{refusal}");
        assert!(refusal.contains("test.schema.bad"), "{refusal}");
        assert!(refusal.contains("not valid JSON"), "{refusal}");
    }

    #[test]
    fn two_declaring_plugins_refuse_the_write_with_both_named() {
        let refusal = check_declaration(
            "DEMO",
            "any.plugin",
            RecordSchemaLookup::Conflicted {
                first: "conflict.first",
                second: "conflict.second",
            },
            &json!(["valid"]),
        )
        .unwrap_err();
        assert!(refusal.contains("DEMO"), "{refusal}");
        assert!(refusal.contains("conflict.first"), "{refusal}");
        assert!(refusal.contains("conflict.second"), "{refusal}");
    }

    /// The gate refuses every pattern form that needs a backtracking matcher,
    /// and accepts a rich plain pattern (classes, quantifiers, alternation,
    /// anchors, inline flags).
    #[test]
    fn a_backtracking_pattern_is_an_invalid_schema() {
        let refused = |pattern: &str| {
            schema_within_limits(&json!({ "pattern": pattern }))
                .err()
                .unwrap_or_else(|| format!("the pattern {pattern:?} was accepted"))
        };
        for pattern in [
            r"(?=x)",
            r"(?!x)",
            r"(?<=x)",
            r"(?<!x)", //
            r"\1",
            r"\9",
            r"(x)\1",
            r"(?P<name>x)",
            r"(?&name)",
        ] {
            let reason = refused(pattern);
            assert!(reason.contains("backtracking"), "{pattern:?}: {reason}");
        }
        // Escaped forms stay plain: an escaped backslash before a digit is a
        // literal, not a back-reference.
        assert!(schema_within_limits(&json!({ "pattern": r"\\1" })).is_ok());
        let plain = r"^[a-zA-Z_]+(-section)?\d{2,4}(extra)*suffix\?alt\|other$|(?i)named";
        assert!(
            schema_within_limits(&json!({ "pattern": plain })).is_ok(),
            "classes, quantifiers, alternation, anchors and flags need no backtracking"
        );
        // The length limit stands next to the form scan.
        let long_plain = format!("^a{}b$", "x?".repeat(200));
        assert!(schema_within_limits(&json!({ "pattern": long_plain })).is_err());
    }

    #[test]
    fn another_plugin_may_not_write_a_declared_app() {
        let schema = json!({ "type": "array", "items": { "type": "string" } });
        let refusal = check_declaration(
            "DEMO",
            "other.plugin",
            declared("owner.plugin", 1, &schema, 11),
            &json!(["valid"]),
        )
        .unwrap_err();
        assert!(refusal.contains("DEMO"), "{refusal}");
        assert!(refusal.contains("owner.plugin"), "{refusal}");
        assert!(refusal.contains("other.plugin"), "{refusal}");
        // The declaring plugin's own write is validated, not refused.
        assert!(check_declaration(
            "DEMO",
            "owner.plugin",
            declared("owner.plugin", 1, &schema, 11),
            &json!(["valid"])
        )
        .is_ok());
    }

    #[test]
    fn a_record_outside_its_declared_schema_is_refused_with_paths() {
        let schema = json!({ "type": "array", "items": { "type": "string" } });
        let refusal = check_declaration(
            "DEMO",
            "owner.plugin",
            declared("owner.plugin", 1, &schema, 12),
            &json!(["ok", 7]),
        )
        .unwrap_err();
        assert!(refusal.contains("/1"), "{refusal}");
        assert!(check_declaration(
            "DEMO",
            "owner.plugin",
            declared("owner.plugin", 1, &schema, 12),
            &json!(["ok", "7"])
        )
        .is_ok());
    }

    #[test]
    fn an_unknowable_schema_refuses_the_write_fail_closed() {
        // Passes the bounds but does not compile.
        let schema = json!({ "type": "no-such-type" });
        let refusal = check_declaration(
            "DEMO",
            "owner.plugin",
            declared("owner.plugin", 1, &schema, 13),
            &json!(["anything"]),
        )
        .unwrap_err();
        assert!(refusal.contains("invalid JSON schema"), "{refusal}");
        // Outside the bounds the refusal names the limit, before any compile.
        let schema = json!({ "properties": { "a": { "$ref": "#" } } });
        let refusal = check_declaration(
            "DEMO",
            "owner.plugin",
            declared("owner.plugin", 1, &schema, 13),
            &json!(["anything"]),
        )
        .unwrap_err();
        assert!(refusal.contains("$ref"), "{refusal}");
    }

    #[test]
    fn a_reloaded_plugin_is_never_served_its_previous_validator() {
        let schema = json!({ "type": "array", "items": { "type": "string" } });
        let first = declared("owner.plugin", 1, &schema, 1);
        let compiled = match &first {
            RecordSchemaLookup::Declared(found) => compiled_validator(found, "CACHE").unwrap(),
            other => panic!("expected a declared schema, got {other:?}"),
        };
        assert!(compiled.validate(&json!(["a"])).is_ok());
        // The same declaration again is served from the cache.
        let again = match &first {
            RecordSchemaLookup::Declared(found) => compiled_validator(found, "CACHE").unwrap(),
            other => panic!("expected a declared schema, got {other:?}"),
        };
        assert!(again.validate(&json!(["b"])).is_ok());
        // A reload mints a new process identity: the new schema (same app and
        // version) is what validates afterwards.
        let changed = json!({ "type": "array", "items": { "type": "integer" } });
        let reloaded = declared("owner.plugin", 1, &changed, 2);
        let compiled = match &reloaded {
            RecordSchemaLookup::Declared(found) => compiled_validator(found, "CACHE").unwrap(),
            other => panic!("expected a declared schema, got {other:?}"),
        };
        assert!(compiled.validate(&json!([1])).is_ok());
        // A schema outside the limits never compiles into the cache.
        let hostile = json!({ "properties": { "a": { "$ref": "#" } } });
        let hostile = declared("owner.plugin", 2, &hostile, 2);
        match &hostile {
            RecordSchemaLookup::Declared(found) => {
                assert!(compiled_validator(found, "CACHE").is_err());
            }
            other => panic!("expected a declared schema, got {other:?}"),
        }
    }

    /// The public entry with no loaded plugins (the host's empty registry):
    /// no app is gated. Runs under an installed empty manager so the
    /// thread-local state is pinned for the call.
    #[test]
    fn the_gate_with_an_empty_registry_lets_every_write_through() {
        crate::plugin::external::with_fresh_installed_manager(|| {
            let app = crate::app::OpenCADStudio::new_for_test();
            assert!(
                check_plugin_record_write(&app, "any.plugin", "DEMO", &json!([1, 2])).is_ok(),
                "no schema is declared, so nothing is checked"
            );
        });
    }
}
