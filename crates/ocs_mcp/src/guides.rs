//! The embedded workflow guides, served as `cad://guides/{name}` resources
//! and through the `guide` read op. Texts are compiled in from
//! `docs/automation/`.

use serde_json::{Value, json};
pub(crate) const GUIDES: &[(&str, &str, &str)] = &[
    (
        "workflow",
        "CAD automation workflow",
        include_str!("../../../docs/automation/guides/workflow.md"),
    ),
    (
        "architecture",
        "Architectural vectorization",
        include_str!("../../../docs/automation/guides/architecture.md"),
    ),
    (
        "capture",
        "Captures and visual verification",
        include_str!("../../../docs/automation/guides/capture.md"),
    ),
    (
        "plugin-panels",
        "Plugin panel surfaces",
        include_str!("../../../docs/automation/guides/plugin-panels.md"),
    ),
    (
        "batch-bindings",
        "Dependent batch steps",
        include_str!("../../../docs/automation/batch-bindings.md"),
    ),
];

pub(crate) fn guide_resources() -> Vec<Value> {
    GUIDES.iter().map(|(name, title, _)| json!({
        "uri":format!("cad://guides/{name}"), "name":name, "title":title, "mimeType":"text/markdown"
    })).collect()
}

pub(crate) fn guide_resource(name: &str) -> Result<Value, String> {
    let (_, _, text) = GUIDES.iter().find(|(key, _, _)| *key == name)
        .ok_or_else(|| format!("Unknown guide '{name}'; use ocs_read op guide without parameters.name to list guides"))?;
    Ok(
        json!({"contents":[{"uri":format!("cad://guides/{name}"),"mimeType":"text/markdown","text":text}]}),
    )
}


