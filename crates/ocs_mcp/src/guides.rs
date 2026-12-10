//! The embedded workflow guides, served three ways: as
//! `cad://guides/{name}` resources, through the `guide` read op, and as
//! MCP prompts (one per guide, with an optional free-text `focus`
//! argument appended to the message). Texts are compiled in from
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

/// One-line prompt description: the guide's first heading text.
fn prompt_description(text: &str) -> String {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .map(|line| line.trim_start_matches('#').trim().to_string())
        .unwrap_or_default()
}

/// The guides as MCP prompt descriptors (`prompts/list`).
pub(crate) fn guide_prompts() -> Vec<Value> {
    GUIDES
        .iter()
        .map(|(name, title, text)| {
            json!({
                "name": name,
                "title": title,
                "description": prompt_description(text),
                "arguments": [{
                    "name": "focus",
                    "description": "Optional focus or question to append to the guide",
                    "required": false
                }]
            })
        })
        .collect()
}

/// One guide as a `prompts/get` result: a single user message carrying
/// the guide text, with the optional `focus` appended when supplied.
pub(crate) fn guide_prompt(name: &str, focus: Option<&str>) -> Result<Value, String> {
    let (_, title, text) = GUIDES
        .iter()
        .find(|(key, _, _)| *key == name)
        .ok_or_else(|| format!("Unknown prompt '{name}'"))?;
    let mut body = text.to_string();
    if let Some(focus) = focus.filter(|focus| !focus.trim().is_empty()) {
        body.push_str("\n\nFocus: ");
        body.push_str(focus.trim());
    }
    Ok(json!({
        "description": title,
        "messages": [{
            "role": "user",
            "content": {"type": "text", "text": body}
        }]
    }))
}

pub(crate) fn guide_resource(name: &str) -> Result<Value, String> {
    let (_, _, text) = GUIDES.iter().find(|(key, _, _)| *key == name)
        .ok_or_else(|| format!("Unknown guide '{name}'; use ocs_read op guide without parameters.name to list guides"))?;
    Ok(
        json!({"contents":[{"uri":format!("cad://guides/{name}"),"mimeType":"text/markdown","text":text}]}),
    )
}


