//! The shipped customization file against the whole command registry: every
//! toolbar and Quick Access Toolbar button starts a command. (The menus may
//! list commands OCS does not have yet; the menu bar hides those.)

use crate::ui::cui::{main_cui, ToolbarItem};

#[test]
fn every_toolbar_button_starts_a_command() {
    // A command registered by name, an application command by name, prefix
    // or test, a point modifier, or a command the ribbon runs.
    crate::app::commands::publish_runnable();
    let file = main_cui();
    let qat = file.qat.iter().flat_map(|qat| qat.items.iter());
    let items = file
        .toolbars
        .iter()
        .flat_map(|toolbar| toolbar.items.iter())
        .chain(qat);
    let mut unknown: Vec<&str> = items
        .filter_map(|item| match item {
            ToolbarItem::Tool(tool) if !crate::ui::runnable::runs(&tool.command) => {
                Some(tool.command.as_str())
            }
            _ => None,
        })
        .collect();
    unknown.sort_unstable();
    unknown.dedup();
    assert!(unknown.is_empty(), "no command starts: {unknown:#?}");
}
