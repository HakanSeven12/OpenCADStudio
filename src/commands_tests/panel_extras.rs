use crate::modules::panel_extras::*;
use std::sync::OnceLock;
use crate::modules::{IconKind, ModuleEvent, ToolDef};

#[test]
fn every_tool_command_is_registered() {
    let registered = crate::command::all_registered_command_names();
    for command in all().flat_map(|extras| extras.tools()).flat_map(|tool| {
        std::iter::once(tool.command()).chain(tool.options.iter().map(|o| o.0))
    }) {
        // A command line answers prompts after `;`; DIMTEDIT_LEFT and
        // the like are DIMTEDIT with an answer, `_MTED PARAGRAPH` the
        // Text Editor's `_MTED` with its tool.
        let verb = command.split(';').next().unwrap_or(command);
        let verb = verb.split_whitespace().next().unwrap_or(verb);
        let base = verb.split('_').next().unwrap_or(verb);
        assert!(
            registered.contains(&verb) || registered.contains(&base),
            "{command} is not registered"
        );
    }
}
