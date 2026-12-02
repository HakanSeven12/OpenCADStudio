//! The section tools are on the Model tab and in the Draw menu, each with an
//! icon of its own. The test sits in the application because SECTION,
//! SECTIONCULL and FLATSHOT are registered here, not in the UI crate.
use crate::modules::{ModuleEvent, RibbonItem};

const SECTION_TOOLS: [&str; 4] = ["SECTIONPLANE", "SECTION", "SECTIONCULL", "FLATSHOT"];

#[test]
fn the_model_tab_has_a_section_panel_that_runs_each_section_tool() {
    let model = crate::modules::registry::all_modules()
        .into_iter()
        .find(|module| module.id() == "model")
        .expect("the Model tab");
    let panel = model
        .ribbon_groups()
        .iter()
        .find(|group| group.title == "Section")
        .expect("a Section panel on the Model tab");
    let commands: Vec<String> = panel
        .tools
        .iter()
        .map(|item| match item {
            RibbonItem::Tool(tool)
            | RibbonItem::LabeledTool(tool)
            | RibbonItem::LargeTool(tool) => match &tool.event {
                ModuleEvent::Command(command) => command.clone(),
                _ => panic!("{} does not run a command", tool.id),
            },
            _ => panic!("the Section panel holds only buttons"),
        })
        .collect();
    assert_eq!(commands, SECTION_TOOLS);
    let known = crate::command::all_registered_command_names();
    for command in SECTION_TOOLS {
        assert!(known.contains(&command), "{command} is not registered");
    }
}

#[test]
fn each_section_tool_has_an_icon_of_its_own() {
    let icons: Vec<&[u8]> = SECTION_TOOLS
        .iter()
        .map(|command| {
            crate::modules::registry::command_icon(command)
                .unwrap_or_else(|| panic!("{command} has no icon"))
        })
        .collect();
    for (n, a) in icons.iter().enumerate() {
        for (m, b) in icons.iter().enumerate().skip(n + 1) {
            assert_ne!(
                a, b,
                "{} and {} share an icon",
                SECTION_TOOLS[n], SECTION_TOOLS[m]
            );
        }
    }
}

#[test]
fn the_draw_menu_offers_each_section_tool() {
    // The menu search lists only items whose command is known, so this also
    // proves that none of them shows greyed out.
    let path = format!("{} › {}", crate::t!("Draw"), crate::t!("Section"));
    let lines: Vec<&str> = crate::ui::menu_bar::search_entries()
        .into_iter()
        .filter(|entry| entry.path == path)
        .map(|entry| entry.line)
        .collect();
    assert_eq!(lines, SECTION_TOOLS);
}
