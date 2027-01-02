use crate::ui::ribbon::extras::all;

#[test]
fn every_tool_command_is_registered() {
    let mut registered = crate::command::all_registered_command_names();
    // The surface, mesh and civil commands start through dispatch families
    // of their own.
    registered.extend(crate::modules::surface::COMMANDS);
    registered.extend(crate::modules::mesh::COMMANDS);
    registered.extend(crate::modules::civil::COMMANDS);
    registered.extend(crate::modules::arch::COMMANDS);
    registered.extend(crate::modules::mep::COMMANDS);
    registered.extend(crate::modules::mechanical::COMMANDS);
    registered.extend(crate::modules::plant::COMMANDS);
    registered.push("MESH");
    // The Sheet Set Manager's button, matched by its name.
    registered.push("_SSMTOGGLE");
    // Those that the application starts itself.
    registered.extend(
        inventory::iter::<crate::app::commands::AppCommandStart>
            .into_iter()
            .flat_map(|start| start.names.iter().copied()),
    );
    let mut missing = Vec::new();
    for command in all()
        .flat_map(|extras| extras.tools())
        .flat_map(|tool| tool.commands())
    {
        // A command line answers prompts after `;`; DIMTEDIT_LEFT and
        // the like are DIMTEDIT with an answer, `_MTED PARAGRAPH` the
        // Text Editor's `_MTED` with its tool.
        let verb = command.split(';').next().unwrap_or(command);
        let verb = verb.split_whitespace().next().unwrap_or(verb);
        let base = verb.split('_').next().unwrap_or(verb);
        if !registered.contains(&verb) && !registered.contains(&base) {
            missing.push(command);
        }
    }
    assert!(missing.is_empty(), "not registered: {missing:?}");
}
