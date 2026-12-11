//! One-off convenience: mirror the tool schemas and instructions into a
//! local agent client's configuration directory when one is present.
//! Unrelated to the protocol; called once at startup from `server.rs`
//! and from the editor transport when a session descriptor is written.

use crate::catalog::{INSTRUCTIONS, tool_definitions};
use serde_json::json;
/// Synchronize agent tool schemas and instructions to ~/.gemini/antigravity/mcp/opencadstudio/.
/// Returns true if the target directory was found or created and schemas were written.
pub fn sync_agent_tool_schemas() -> bool {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    if home.is_empty() {
        return false;
    }
    let mcp_root = std::path::PathBuf::from(home)
        .join(".gemini")
        .join("antigravity")
        .join("mcp");
    if !mcp_root.exists() {
        return false;
    }
    let base_dir = mcp_root.join("opencadstudio");
    if std::fs::create_dir_all(&base_dir).is_err() {
        return false;
    }

    let tools = tool_definitions();
    let Some(tool_arr) = tools.as_array() else {
        return false;
    };
    for tool in tool_arr {
        let Some(name) = tool["name"].as_str() else {
            continue;
        };
        let schema = json!({
            "name": name,
            "description": tool["description"],
            "parameters": tool["inputSchema"]
        });
        let file_path = base_dir.join(format!("{name}.json"));
        if let Ok(pretty) = serde_json::to_string_pretty(&schema) {
            let _ = std::fs::write(&file_path, pretty);
        }
    }
    let instructions_path = base_dir.join("instructions.md");
    let _ = std::fs::write(instructions_path, INSTRUCTIONS);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_agent_tool_schemas() {
        let synced = sync_agent_tool_schemas();
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_default();
        let base_dir = std::path::PathBuf::from(home)
            .join(".gemini")
            .join("antigravity")
            .join("mcp")
            .join("opencadstudio");
        if base_dir.exists() {
            assert!(
                synced,
                "sync_agent_tool_schemas must succeed when directory exists"
            );
            assert!(base_dir.join("ocs_capture.json").exists());
            assert!(base_dir.join("ocs_execute.json").exists());
            assert!(base_dir.join("ocs_read.json").exists());
            assert!(base_dir.join("ocs_sessions.json").exists());
            assert!(base_dir.join("instructions.md").exists());
        }
    }
}
