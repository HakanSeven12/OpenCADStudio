//! Offline validation of application-owned JSON Schema contracts.
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};

fn format_validation_error(error: jsonschema::ValidationError<'_>, path: &str) -> String {
    let field = match error.kind() {
        jsonschema::error::ValidationErrorKind::Required { property } => property.as_str(),
        jsonschema::error::ValidationErrorKind::AdditionalProperties { unexpected } => {
            unexpected.first().map(String::as_str)
        }
        _ => None,
    };
    let suffix = field
        .map(|key| format!("/{}", key.replace('~', "~0").replace('/', "~1")))
        .unwrap_or_default();
    format!("{path}{}{suffix}: {error}", error.instance_path())
}

pub fn compile_validator(schema: &Value) -> Result<jsonschema::Validator, String> {
    jsonschema::validator_for(schema).map_err(|e| format!("invalid JSON schema: {e}"))
}

pub fn validate_with_validator(
    validator: &jsonschema::Validator,
    value: &Value,
    path: &str,
) -> Result<(), String> {
    validator
        .validate(value)
        .map_err(|error| format_validation_error(error, path))
}

/// The compiled validator kept under `key`, built from `schema` on first use.
/// Only application-owned schemas enter this cache; client payloads are instances,
/// never schemas. Disable JSON Schema HTTP/file resolution at the dependency level.
fn cached_validator(
    key: Cow<'static, str>,
    schema: impl FnOnce() -> Result<Value, String>,
) -> Result<Arc<jsonschema::Validator>, String> {
    static VALIDATORS: LazyLock<Mutex<HashMap<Cow<'static, str>, Arc<jsonschema::Validator>>>> =
        LazyLock::new(Default::default);
    let cached = {
        let cache = VALIDATORS.lock().unwrap_or_else(|e| e.into_inner());
        cache.get(&key).map(Arc::clone)
    };
    if let Some(validator) = cached {
        return Ok(validator);
    }
    // Compiled with the cache unlocked: a schema may be slow to compile.
    let compiled = Arc::new(compile_validator(&schema()?)?);
    let mut cache = VALIDATORS.lock().unwrap_or_else(|e| e.into_inner());
    Ok(Arc::clone(cache.entry(key).or_insert(compiled)))
}

/// Cache validators by a static schema identifier so fixed inline and entity
/// contracts never re-serialize their JSON schema on every validation call.
pub fn validate_static_schema(
    key: &'static str,
    build: impl FnOnce() -> Result<Value, String>,
    value: &Value,
    path: &str,
) -> Result<(), String> {
    let validator = cached_validator(Cow::Borrowed(key), build)?;
    validate_with_validator(&validator, value, path)
}

/// Validate `value` against `schema`, whose text is its key in the cache.
pub fn validate_shape(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    let validator = cached_validator(Cow::Owned(schema.to_string()), || Ok(schema.clone()))?;
    validate_with_validator(&validator, value, path)
}

#[cfg(test)]
mod tests {
    use super::{validate_shape, validate_static_schema};
    use serde_json::json;

    #[test]
    fn a_schema_that_does_not_compile_does_not_stop_later_validations() {
        let bad = json!({"type": "no-such-type"});
        assert!(
            validate_shape(&bad, &json!(1), "").is_err(),
            "the bad schema must return Err instead of panicking"
        );

        let good = json!({"type": "integer"});
        assert_eq!(validate_shape(&good, &json!(1), ""), Ok(()));
        assert!(validate_shape(&good, &json!("text"), "").is_err());

        assert!(
            validate_static_schema("test-good-int", || Ok(json!({"type": "integer"})), &json!(42), "").is_ok()
        );
        assert!(
            validate_static_schema("test-good-int", || Ok(json!({"type": "integer"})), &json!("no"), "").is_err()
        );
    }
}
