//! New names for the elements of a customization file, followed by
//! everything in it that refers to them.

use std::collections::HashMap;

use super::{command, CuiFile, Menu, MenuItem, ToolbarItem};

/// The new names by the old ones, lower case. What is not in them keeps its
/// name: an element of the file below, say.
#[derive(Clone, Debug, Default)]
pub struct Renames {
    pub commands: HashMap<String, String>,
    /// By alias.
    pub toolbars: HashMap<String, String>,
    /// Pull-down menus, the ones inside them too.
    pub menus: HashMap<String, String>,
    pub ribbon_tabs: HashMap<String, String>,
    pub ribbon_panels: HashMap<String, String>,
}

/// `file` with its elements, and what refers to them, under the names `to`
/// gives.
pub fn renamed(file: &CuiFile, to: &Renames) -> CuiFile {
    fn name(names: &HashMap<String, String>, at: &mut String) {
        if let Some(new) = names.get(&at.to_ascii_lowercase()) {
            *at = new.clone();
        }
    }
    fn menu_names(names: &HashMap<String, String>, menu: &mut Menu) {
        name(names, &mut menu.alias);
        for item in &mut menu.items {
            if let MenuItem::Sub(sub) = item {
                menu_names(names, sub);
            }
        }
    }
    let mut out = file.clone();
    for def in &mut out.commands {
        name(&to.commands, &mut def.id);
    }
    for id in out.toolboxes.iter_mut().flat_map(|t| &mut t.order) {
        name(&to.commands, id);
    }
    command::for_each_tool(&mut out, &mut |tool| name(&to.commands, &mut tool.cmd));
    for accelerator in &mut out.accelerators {
        name(&to.commands, &mut accelerator.command);
    }
    for action in &mut out.double_clicks {
        name(&to.commands, &mut action.command);
    }
    for slot in out.mouse_buttons.iter_mut().flat_map(|g| &mut g.slots) {
        name(&to.commands, &mut slot.command);
    }
    for toolbar in &mut out.toolbars {
        name(&to.toolbars, &mut toolbar.alias);
    }
    let qat = out.qat.iter_mut().flat_map(|qat| &mut qat.items);
    let toolbars = out.toolbars.iter_mut().flat_map(|t| &mut t.items);
    for item in toolbars.chain(qat) {
        if let ToolbarItem::Flyout(flyout) = item {
            name(&to.toolbars, &mut flyout.target);
        }
    }
    for menu in &mut out.menus {
        menu_names(&to.menus, menu);
    }
    for panel in &mut out.ribbon_panels {
        name(&to.ribbon_panels, &mut panel.alias);
    }
    for tab in &mut out.ribbon_tabs {
        name(&to.ribbon_tabs, &mut tab.alias);
        for panel in &mut tab.panels {
            name(&to.ribbon_panels, panel);
        }
        for (panel, _) in &mut tab.collapse {
            name(&to.ribbon_panels, panel);
        }
    }
    for tab in out.tab_rules.iter_mut().flat_map(|rule| &mut rule.tabs) {
        name(&to.ribbon_tabs, tab);
    }
    for workspace in &mut out.workspaces {
        for shown in &mut workspace.toolbars {
            name(&to.toolbars, &mut shown.alias);
        }
        for menu in workspace.menus.iter_mut().flatten() {
            name(&to.menus, &mut menu.id);
        }
        for known in &mut workspace.known_menus {
            name(&to.menus, known);
        }
        for tab in workspace.ribbon_tabs.iter_mut().flatten() {
            name(&to.ribbon_tabs, &mut tab.id);
            for panel in &mut tab.panels {
                name(&to.ribbon_panels, &mut panel.id);
            }
        }
        for known in &mut workspace.known_tabs {
            name(&to.ribbon_tabs, known);
        }
        for id in &mut workspace.on_switch {
            name(&to.commands, id);
        }
    }
    out
}

/// The alias and title of `menu` and of every menu in it.
pub fn menu_ids(menu: &Menu, out: &mut Vec<(String, String)>) {
    out.push((menu.alias.clone(), menu.title.clone()));
    for item in &menu.items {
        if let MenuItem::Sub(sub) = item {
            menu_ids(sub, out);
        }
    }
}
