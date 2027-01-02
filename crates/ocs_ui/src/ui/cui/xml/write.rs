//! Writing the model as a `CustSection`.

use std::borrow::Cow;

use super::names::{cli_command, control_name, KeyCombo};
use super::props::write_properties;
use super::{close, escape, open, tag_of, text_element, write_kept, CUSTOM_GROUP};
use crate::ui::cui::command::{self, CommandDef};
use crate::ui::cui::ribbon::{PanelItem, PanelRow, RibbonPanelDef, RibbonTabDef};
use crate::ui::cui::{
    CuiFile, Menu, MenuItem, Tool, Toolbar, ToolbarItem, ToolbarPos, Tristate, Workspace,
};

/// Where kept source text goes back, by its element name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Home {
    Header,
    Accelerators,
    DoubleClicks,
    PopMenus,
    Toolbars,
    Ribbon,
    Properties,
    MenuRoot,
}

fn home(raw: &str) -> Home {
    match tag_of(raw) {
        "CommonConfiguration" | "LSPFiles" => Home::Header,
        "MenuAccelerator" => Home::Accelerators,
        "DoubleClickAction" => Home::DoubleClicks,
        "PropertyGroup" | "Entity" => Home::Properties,
        "PopMenu" => Home::PopMenus,
        "Toolbar" => Home::Toolbars,
        tag if tag.starts_with("Ribbon") && !tag.ends_with("Root") => Home::Ribbon,
        _ => Home::MenuRoot,
    }
}

/// Write a customization file as text.
pub fn write(file: &CuiFile) -> String {
    let file = with_commands(file);
    let kept = |at: Home| -> Vec<String> {
        file.extra
            .iter()
            .filter(|raw| home(raw) == at)
            .cloned()
            .collect()
    };
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    out.push_str("<CustSection xml:lang=\"en-US\">\n");
    open(
        &mut out,
        1,
        "FileVersion",
        &[
            ("MajorVersion", "0".into()),
            ("MinorVersion", "6".into()),
            ("IncrementalVersion", "0".into()),
            ("UserVersion", "0".into()),
        ],
        true,
    );
    let header = kept(Home::Header);
    // A switch list of its own is written even without workspaces: it can
    // leave out ones of the file below.
    let workspaces = !file.workspaces.is_empty() || file.workspace_list.is_some();
    if !header.is_empty() || workspaces || !file.lisp_files.is_empty() {
        open(&mut out, 1, "Header", &[], false);
        write_kept(&mut out, &header, 2);
        if workspaces {
            write_workspaces(&mut out, &file, 2);
        }
        write_lisp_files(&mut out, &file, 2);
        close(&mut out, 1, "Header");
    }
    open(
        &mut out,
        1,
        "MenuGroup",
        &[("Name", file.group.clone())],
        false,
    );
    write_commands(&mut out, &file, 2);
    open(&mut out, 2, "MenuRoot", &[], false);
    write_accelerators(&mut out, &file, &kept(Home::Accelerators), 3);
    write_menus(&mut out, &file, &kept(Home::PopMenus), 3);
    let toolbars = kept(Home::Toolbars);
    if !file.toolbars.is_empty() || !toolbars.is_empty() {
        open(&mut out, 3, "ToolbarRoot", &[], false);
        for toolbar in &file.toolbars {
            write_toolbar(&mut out, toolbar, 4);
        }
        write_kept(&mut out, &toolbars, 4);
        close(&mut out, 3, "ToolbarRoot");
    }
    write_ribbon(&mut out, &file, &kept(Home::Ribbon), 3);
    write_mouse_buttons(&mut out, &file, 3);
    write_double_clicks(&mut out, &file, &kept(Home::DoubleClicks), 3);
    write_properties(&mut out, &file, &kept(Home::Properties), 3);
    write_kept(&mut out, &kept(Home::MenuRoot), 3);
    close(&mut out, 2, "MenuRoot");
    close(&mut out, 1, "MenuGroup");
    out.push_str("</CustSection>\n");
    out
}

/// The LISP files; one that is off says so, which other programs skip.
fn write_lisp_files(out: &mut String, file: &CuiFile, depth: usize) {
    if file.lisp_files.is_empty() {
        return;
    }
    open(out, depth, "LSPFiles", &[], false);
    for one in &file.lisp_files {
        let off = if one.load { "" } else { " OcsLoad=\"0\"" };
        out.push_str(&"  ".repeat(depth + 1));
        out.push_str(&format!("<LSPFile{off}>{}</LSPFile>\n", escape(&one.path)));
    }
    close(out, depth, "LSPFiles");
}

/// `file` with every place referring to a command: a tool still written
/// out whole (one an edit just made) refers to the command with its macro,
/// or to a new one, as the file has no place for a whole tool.
fn with_commands(file: &CuiFile) -> Cow<'_, CuiFile> {
    let mut whole = false;
    let mut probe = file.clone();
    command::for_each_tool(&mut probe, &mut |tool| {
        whole |= tool.cmd.trim().is_empty() && !tool.command.trim().is_empty();
    });
    if !whole {
        return Cow::Borrowed(file);
    }
    let mut commands = probe.commands.clone();
    command::for_each_tool(&mut probe, &mut |tool| {
        if !tool.cmd.trim().is_empty() || tool.command.trim().is_empty() {
            return;
        }
        let macro_ = tool.command.trim();
        let found = commands.iter().find(|c| c.macro_.trim() == macro_);
        tool.cmd = match found {
            Some(c) => c.id.clone(),
            None => {
                let id = command::id_for(macro_, |id| {
                    commands.iter().any(|c| c.id.eq_ignore_ascii_case(id))
                });
                commands.push(CommandDef::of(tool, id.clone()));
                id
            }
        };
    });
    probe.commands = commands;
    Cow::Owned(probe)
}

fn write_workspaces(out: &mut String, file: &CuiFile, depth: usize) {
    open(out, depth, "WorkspaceRoot", &[], false);
    open(
        out,
        depth + 1,
        "WorkspaceConfigRoot",
        // What a list knew of goes only with a list of the file's own: with
        // the list its workspaces make, every other one would read as taken
        // out.
        &known_attr(if file.workspace_list.is_some() {
            &file.workspace_known
        } else {
            &[]
        }),
        false,
    );
    for entry in file.switch_list() {
        let display = if entry.display { "true" } else { "false" };
        open(
            out,
            depth + 2,
            "WorkspaceConfig",
            &[("Display", display.into())],
            false,
        );
        text_element(out, depth + 3, "Name", &entry.name);
        close(out, depth + 2, "WorkspaceConfig");
    }
    close(out, depth + 1, "WorkspaceConfigRoot");
    for workspace in &file.workspaces {
        write_workspace(out, file, workspace, depth + 1);
    }
    close(out, depth, "WorkspaceRoot");
}

fn write_workspace(out: &mut String, file: &CuiFile, workspace: &Workspace, depth: usize) {
    let mut attrs = vec![("UID", workspace.uid().to_string())];
    if workspace.menubar != Tristate::Keep {
        attrs.push(("MenuBar", workspace.menubar.on_off_key().to_string()));
    }
    if workspace.default {
        attrs.push(("DefaultWorkspace", "true".to_string()));
    }
    attrs.push(("ToolButtonSize", workspace.button_size.key().to_string()));
    attrs.push(("OcsQatPosition", workspace.qat.key().to_string()));
    let kept: Vec<(&str, String)> = workspace
        .attrs
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect();
    attrs.extend(kept);
    open(out, depth, "Workspace", &attrs, false);
    text_element(out, depth + 1, "Name", &workspace.name);
    if !workspace.description.is_empty() {
        text_element(out, depth + 1, "Description", &workspace.description);
    }
    write_kept(out, &workspace.extra, depth + 1);
    let menus: Vec<(String, bool)> = match &workspace.menus {
        Some(menus) => menus.iter().map(|m| (m.id.clone(), m.display)).collect(),
        None => file.menus.iter().map(|m| (m.alias.clone(), true)).collect(),
    };
    if !menus.is_empty() || workspace.menus.is_some() {
        let known = known_attr(&workspace.known_menus);
        open(out, depth + 1, "WSPopRoot", &known, menus.is_empty());
        if !menus.is_empty() {
            for (id, display) in menus {
                let attrs = [
                    ("Display", if display { "1" } else { "0" }.to_string()),
                    ("MenuGroup", file.group.clone()),
                    ("pUID", id),
                ];
                open(out, depth + 2, "WSPop", &attrs, true);
            }
            close(out, depth + 1, "WSPopRoot");
        }
    }
    if !workspace.toolbars.is_empty() {
        open(out, depth + 1, "WSToolbarRoot", &[], false);
        for toolbar in &workspace.toolbars {
            let mut attrs = vec![
                (
                    "Display",
                    if toolbar.display { "1" } else { "0" }.to_string(),
                ),
                // By the toolbar's ID when it is in this file.
                (
                    "pUID",
                    file.toolbars
                        .iter()
                        .find(|t| t.alias.eq_ignore_ascii_case(&toolbar.alias) && !t.uid.is_empty())
                        .map_or_else(|| toolbar.alias.clone(), |t| t.uid.clone()),
                ),
                ("ToolbarOrient", toolbar.pos.key().to_string()),
            ];
            if toolbar.pos == ToolbarPos::Floating {
                attrs.push(("xval", toolbar.x.to_string()));
                attrs.push(("yval", toolbar.y.to_string()));
                if toolbar.cols != 0 {
                    attrs.push(("OcsColumns", toolbar.cols.to_string()));
                }
            } else {
                attrs.push(("dockrow", toolbar.row.to_string()));
                attrs.push(("dockcolumn", toolbar.offset.to_string()));
            }
            open(out, depth + 2, "WSToolbar", &attrs, true);
        }
        close(out, depth + 1, "WSToolbarRoot");
    }
    write_panels(out, workspace, depth + 1);
    if let Some(tabs) = &workspace.ribbon_tabs {
        let mut attrs = known_attr(&workspace.known_tabs);
        if workspace.follows_tabs {
            attrs.push(("OcsFollow", "yes".to_string()));
        }
        open(out, depth + 1, "WSRibbonRoot", &attrs, tabs.is_empty());
        if !tabs.is_empty() {
            for tab in tabs {
                let mut attrs = vec![("MenuGroup", file.group.clone()), ("TabId", tab.id.clone())];
                if !tab.display {
                    attrs.push(("Display", "no".to_string()));
                }
                open(
                    out,
                    depth + 2,
                    "WSRibbonTabSourceReference",
                    &attrs,
                    tab.panels.is_empty(),
                );
                if !tab.panels.is_empty() {
                    for panel in &tab.panels {
                        let mut attrs = vec![
                            ("MenuGroup", file.group.clone()),
                            ("PanelId", panel.id.clone()),
                        ];
                        if !panel.display {
                            attrs.push(("Display", "no".to_string()));
                        }
                        open(out, depth + 3, "WSRibbonPanelSourceReference", &attrs, true);
                    }
                    close(out, depth + 2, "WSRibbonTabSourceReference");
                }
            }
            close(out, depth + 1, "WSRibbonRoot");
        }
    }
    open(
        out,
        depth + 1,
        "WSOnSwitchRoot",
        &[],
        workspace.on_switch.is_empty(),
    );
    if !workspace.on_switch.is_empty() {
        for id in &workspace.on_switch {
            open(out, depth + 2, "WSOnSwitch", &[], false);
            open(out, depth + 3, "MenuItem", &[], false);
            open(
                out,
                depth + 4,
                "MacroRef",
                &[("MenuMacroID", id.clone())],
                true,
            );
            close(out, depth + 3, "MenuItem");
            close(out, depth + 2, "WSOnSwitch");
        }
        close(out, depth + 1, "WSOnSwitchRoot");
    }
    close(out, depth, "Workspace");
}

/// A palette's position or size, in whole pixels.
fn px(value: f32) -> String {
    if value.is_finite() {
        format!("{}", value.round() as i64)
    } else {
        "0".to_string()
    }
}

/// The ribbon's display and the panels a workspace places.
fn write_panels(out: &mut String, workspace: &Workspace, depth: usize) {
    open(out, depth, "WSESWRoot", &[], false);
    if workspace.ribbon != Tristate::Keep {
        open(
            out,
            depth + 1,
            "WSESW",
            &[
                ("ClassName", "RIBBON".into()),
                ("Display", workspace.ribbon.yes_no_key().into()),
            ],
            true,
        );
    }
    for panel in &workspace.panels {
        let mut attrs: Vec<(&str, String)> = vec![
            ("ClassName", panel.id.clone()),
            ("Display", panel.display.yes_no_key().to_string()),
        ];
        if let Some(state) = panel.state {
            attrs.push(("Orientation", state.key().to_string()));
        }
        if !panel.stack.is_empty() {
            attrs.push(("StackId", panel.stack.clone()));
        }
        if let Some(order) = panel.order {
            attrs.push(("StackZOrder", order.to_string()));
        }
        if let Some(group) = panel.group {
            attrs.push(("OcsGroup", group.to_string()));
        }
        let nums = [
            ("dockwidth", panel.dock_width),
            ("dockheight", panel.dock_height),
            ("dockxval", panel.dock_x),
            ("dockyval", panel.dock_y),
            ("xval", panel.float_x),
            ("yval", panel.float_y),
            ("Width", panel.float_width),
            ("Height", panel.float_height),
        ];
        for (name, value) in nums {
            if let Some(value) = value {
                attrs.push((name, px(value)));
            }
        }
        for (k, v) in &panel.attrs {
            attrs.push((k.as_str(), v.clone()));
        }
        let empty = panel.title.is_empty();
        open(out, depth + 1, "WSESW", &attrs, empty);
        if !empty {
            text_element(out, depth + 2, "Name", &panel.title);
            close(out, depth + 1, "WSESW");
        }
    }
    for stack in &workspace.stacks {
        let attrs = [
            ("ActivePanel", stack.active.clone()),
            ("Collapse", stack.collapse.clone()),
            ("StackId", stack.id.clone()),
        ];
        open(out, depth + 1, "WSESWStack", &attrs, true);
    }
    write_kept(out, &workspace.kept_panels, depth + 1);
    close(out, depth, "WSESWRoot");
}

/// The toolboxes in order, each with its commands in its order, empty
/// ones too. A toolbox whose order names commands the file does not hold
/// (the user's file ordering shipped ones) keeps it as `OcsOrder`.
fn write_commands(out: &mut String, file: &CuiFile, depth: usize) {
    let mut names = file.toolbox_names();
    // A removed toolbox is written to say so.
    for toolbox in file.toolboxes.iter().filter(|t| t.deleted) {
        let name = toolbox.name.trim();
        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.to_string());
        }
    }
    for name in names {
        let toolbox = file.toolbox(&name);
        let tools = file.toolbox_tools(&name);
        let shown = if name.is_empty() {
            CUSTOM_GROUP.to_string()
        } else {
            name.clone()
        };
        let mut attrs = vec![("Name", shown)];
        if let Some(toolbox) = toolbox {
            let written: Vec<&str> = tools.iter().map(|c| c.id.as_str()).collect();
            let own_order = toolbox.order.len() == written.len()
                && toolbox
                    .order
                    .iter()
                    .zip(&written)
                    .all(|(a, b)| a.eq_ignore_ascii_case(b));
            if !own_order && !toolbox.order.is_empty() {
                attrs.push(("OcsOrder", toolbox.order.join(" ")));
            }
            if !toolbox.was.trim().is_empty() {
                attrs.push(("OcsWas", toolbox.was.clone()));
            }
            if toolbox.deleted {
                attrs.push(("OcsDeleted", "1".to_string()));
            }
        }
        if tools.is_empty() {
            open(out, depth, "MacroGroup", &attrs, true);
            continue;
        }
        open(out, depth, "MacroGroup", &attrs, false);
        for c in tools {
            write_command(out, c, depth + 1);
        }
        close(out, depth, "MacroGroup");
    }
}

fn write_command(out: &mut String, c: &CommandDef, depth: usize) {
    open(out, depth, "MenuMacro", &[("UID", c.id.clone())], false);
    open(out, depth + 1, "Macro", &[], false);
    text_element(out, depth + 2, "Name", &c.name);
    text_element(out, depth + 2, "Command", &c.macro_);
    if !c.help.is_empty() {
        text_element(out, depth + 2, "HelpString", &c.help);
    }
    if let Some(image) = &c.small {
        open(out, depth + 2, "Image", &[("ID", image.to_attr())], true);
    }
    if let Some(image) = c
        .large
        .as_ref()
        .filter(|large| Some(*large) != c.small.as_ref())
    {
        open(
            out,
            depth + 2,
            "LargeImage",
            &[("Name", image.to_attr())],
            true,
        );
    }
    let cli = match c.cli.trim() {
        "" => cli_command(&c.macro_),
        own => own.to_ascii_uppercase(),
    };
    if !cli.is_empty() {
        text_element(out, depth + 2, "CLICommand", &cli);
    }
    close(out, depth + 1, "Macro");
    close(out, depth, "MenuMacro");
}

/// `<MenuItem><MacroRef MenuMacroID="…"/></MenuItem>`.
fn write_macro_ref(out: &mut String, cmd: &str, depth: usize) {
    open(out, depth, "MenuItem", &[], false);
    open(
        out,
        depth + 1,
        "MacroRef",
        &[("MenuMacroID", cmd.to_string())],
        true,
    );
    close(out, depth, "MenuItem");
}

/// The commands' keyboard shortcuts, then the kept ones (those for one
/// platform). An empty key is written as a key combination without one.
fn write_accelerators(out: &mut String, file: &CuiFile, kept: &[String], depth: usize) {
    let accelerators: Vec<_> = file
        .accelerators
        .iter()
        .filter(|a| !a.command.trim().is_empty())
        .collect();
    if accelerators.is_empty() && kept.is_empty() {
        return;
    }
    open(out, depth, "AcceleratorRoot", &[], false);
    for accelerator in accelerators {
        let mut attrs = Vec::new();
        if !accelerator.key.trim().is_empty() {
            let Some(combo) = KeyCombo::from_text(&accelerator.key) else {
                continue;
            };
            if !combo.modifiers.is_empty() {
                attrs.push(("accKeys", combo.modifiers.clone()));
            }
            if combo.is_char() {
                attrs.push(("AccelChar", combo.key.clone()));
            } else {
                attrs.push(("VirtualChar", combo.key.clone()));
            }
            let virtual_key = !combo.is_char();
            attrs.push(("bUseVirtual", virtual_key.to_string()));
        } else {
            attrs.push(("bUseVirtual", "false".to_string()));
        }
        open(out, depth + 1, "MenuAccelerator", &[], false);
        open(out, depth + 2, "Accelerator", &[], false);
        open(out, depth + 3, "KeyCombo", &attrs, true);
        write_macro_ref(out, accelerator.command.trim(), depth + 3);
        close(out, depth + 2, "Accelerator");
        close(out, depth + 1, "MenuAccelerator");
    }
    write_kept(out, kept, depth + 1);
    close(out, depth, "AcceleratorRoot");
}

/// The `UID` attribute of an element that has an ID.
fn uid_attr(uid: &str) -> Vec<(&'static str, String)> {
    if uid.is_empty() {
        Vec::new()
    } else {
        vec![("UID", uid.to_string())]
    }
}

/// What the mouse buttons run: a group per set of keys, the right button
/// first. A button the file says nothing of is a blank one, marked so.
fn write_mouse_buttons(out: &mut String, file: &CuiFile, depth: usize) {
    if file.mouse_buttons.is_empty() {
        return;
    }
    open(out, depth, "MouseButtonRoot", &[], false);
    for group in &file.mouse_buttons {
        open(out, depth + 1, "ButtonGroup", &uid_attr(&group.uid), false);
        text_element(out, depth + 2, "Alias", &group.alias);
        for slot in &group.slots {
            let mut attrs = uid_attr(&slot.uid);
            let command = slot.command.trim();
            if command.is_empty() {
                attrs.push(("BlankLine", "true".to_string()));
                if slot.inherit {
                    attrs.push(("OcsInherit", "true".to_string()));
                }
                open(out, depth + 2, "ButtonItem", &attrs, true);
                continue;
            }
            open(out, depth + 2, "ButtonItem", &attrs, false);
            write_macro_ref(out, command, depth + 3);
            close(out, depth + 2, "ButtonItem");
        }
        close(out, depth + 1, "ButtonGroup");
    }
    close(out, depth, "MouseButtonRoot");
}

/// What a double-click runs, by kind of object. One without a command does
/// nothing.
fn write_double_clicks(out: &mut String, file: &CuiFile, kept: &[String], depth: usize) {
    use crate::ui::cui::mouse;
    if file.double_clicks.is_empty() && kept.is_empty() {
        return;
    }
    open(out, depth, "DoubleClickRoot", &[], false);
    for action in &file.double_clicks {
        let mut attrs = vec![("DxfName", mouse::file_kind(&action.kind).to_string())];
        attrs.extend(uid_attr(&action.uid));
        open(out, depth + 1, "DoubleClickAction", &attrs, false);
        let name = action.name.trim();
        let name = if name.is_empty() {
            mouse::kind_name(&action.kind)
        } else {
            name
        };
        text_element(out, depth + 2, "Name", name);
        if !action.command.trim().is_empty() {
            write_macro_ref(out, action.command.trim(), depth + 2);
        }
        close(out, depth + 1, "DoubleClickAction");
    }
    write_kept(out, kept, depth + 1);
    close(out, depth, "DoubleClickRoot");
}

/// The pull-down menus (`POP1`…), their submenus, the right-click menus,
/// then the kept ones.
fn write_menus(out: &mut String, file: &CuiFile, kept: &[String], depth: usize) {
    if file.menus.is_empty() && file.shortcut_menus.is_empty() && kept.is_empty() {
        return;
    }
    open(out, depth, "PopMenuRoot", &[], false);
    let mut subs: Vec<&Menu> = Vec::new();
    for (index, menu) in file.menus.iter().enumerate() {
        write_menu(
            out,
            menu,
            Some(format!("POP{}", index + 1)),
            depth + 1,
            &mut subs,
        );
    }
    for menu in &file.shortcut_menus {
        if menu.aliases.is_empty() {
            write_menu(out, menu, Some(menu.alias.clone()), depth + 1, &mut subs);
        } else {
            // Its own ID, and each of its aliases.
            write_menu(out, menu, None, depth + 1, &mut subs);
        }
    }
    // Submenus are menus of their own the items refer to.
    while let Some(sub) = subs.pop() {
        let mut more = Vec::new();
        write_menu(out, sub, None, depth + 1, &mut more);
        subs.extend(more.into_iter().rev());
    }
    write_kept(out, kept, depth + 1);
    close(out, depth, "PopMenuRoot");
}

fn write_menu<'m>(
    out: &mut String,
    menu: &'m Menu,
    alias: Option<String>,
    depth: usize,
    subs: &mut Vec<&'m Menu>,
) {
    let uid = if alias.as_deref() == Some(menu.alias.as_str()) {
        // A right-click menu: its alias is the fixed one.
        crate::ui::cui::ids::shortcut_menu_id(&menu.alias)
    } else {
        menu.alias.clone()
    };
    let mut attrs = vec![("UID", uid)];
    if !menu.generated.is_empty() {
        attrs.push(("OcsGenerated", menu.generated.clone()));
    }
    if menu.deleted {
        attrs.push(("OcsDeleted", "1".to_string()));
    }
    open(out, depth, "PopMenu", &attrs, false);
    if let Some(alias) = alias {
        text_element(out, depth + 1, "Alias", &alias);
    }
    for alias in &menu.aliases {
        text_element(out, depth + 1, "Alias", alias);
    }
    text_element(out, depth + 1, "Name", &menu.title);
    let mut found = Vec::new();
    for item in &menu.items {
        match item {
            MenuItem::Item(tool) => {
                open(out, depth + 1, "PopMenuItem", &[], false);
                if !tool.label.is_empty() {
                    text_element(out, depth + 2, "NameRef", &tool.label);
                }
                write_macro_ref(out, &tool.cmd, depth + 2);
                close(out, depth + 1, "PopMenuItem");
            }
            MenuItem::Sub(sub) => {
                open(
                    out,
                    depth + 1,
                    "PopMenuRef",
                    &[("pUID", sub.alias.clone())],
                    true,
                );
                found.push(sub);
            }
            MenuItem::Separator => open(
                out,
                depth + 1,
                "PopMenuItem",
                &[("IsSeparator", "true".into())],
                true,
            ),
            MenuItem::Kept(raw) => write_kept(out, std::slice::from_ref(raw), depth + 1),
        }
    }
    write_kept(out, &menu.extra, depth + 1);
    close(out, depth, "PopMenu");
    // Written in their order after this one.
    subs.extend(found.into_iter().rev());
}

fn write_toolbar(out: &mut String, toolbar: &Toolbar, depth: usize) {
    let mut attrs = vec![
        ("ToolbarOrient", toolbar.pos.key().to_string()),
        (
            "ToolbarVisible",
            if toolbar.display { "show" } else { "hide" }.to_string(),
        ),
        ("rows", toolbar.rows.to_string()),
        (
            "UID",
            if toolbar.uid.is_empty() {
                toolbar.alias.clone()
            } else {
                toolbar.uid.clone()
            },
        ),
        ("xval", toolbar.x.to_string()),
        ("yval", toolbar.y.to_string()),
    ];
    if toolbar.deleted {
        attrs.push(("OcsDeleted", "1".to_string()));
    }
    open(out, depth, "Toolbar", &attrs, false);
    text_element(out, depth + 1, "Alias", &toolbar.alias);
    text_element(out, depth + 1, "Name", &toolbar.title);
    write_toolbar_items(out, &toolbar.items, depth + 1);
    write_kept(out, &toolbar.extra, depth + 1);
    close(out, depth, "Toolbar");
}

fn write_toolbar_items(out: &mut String, items: &[ToolbarItem], depth: usize) {
    for item in items {
        match item {
            ToolbarItem::Tool(tool) => write_button(out, tool, depth),
            ToolbarItem::Flyout(flyout) => {
                let attrs = [
                    ("UseOwnIcon", flyout.own_icon.is_some().to_string()),
                    ("pTargetAlias", flyout.target.clone()),
                ];
                open(out, depth, "ToolbarFlyout", &attrs, false);
                text_element(out, depth + 1, "FlyoutName", &flyout.title);
                if let Some(image) = &flyout.own_icon {
                    open(out, depth + 1, "Image", &[("ID", image.to_attr())], true);
                }
                close(out, depth, "ToolbarFlyout");
            }
            ToolbarItem::Separator => open(
                out,
                depth,
                "ToolbarButton",
                &[("IsSeparator", "true".into())],
                true,
            ),
            ToolbarItem::Control(kind, width) => {
                let mut attrs = vec![("Control", control_name(*kind).to_string())];
                if let Some(width) = width {
                    attrs.push(("Width", width.to_string()));
                }
                open(out, depth, "ToolbarControl", &attrs, true)
            }
            ToolbarItem::Kept(raw) => write_kept(out, std::slice::from_ref(raw), depth),
        }
    }
}

fn write_button(out: &mut String, tool: &Tool, depth: usize) {
    open(out, depth, "ToolbarButton", &[], false);
    if !tool.label.is_empty() {
        text_element(out, depth + 1, "Name", &tool.label);
    }
    write_macro_ref(out, &tool.cmd, depth + 1);
    close(out, depth, "ToolbarButton");
}

fn write_ribbon(out: &mut String, file: &CuiFile, kept: &[String], depth: usize) {
    if file.ribbon_panels.is_empty()
        && file.ribbon_tabs.is_empty()
        && file.tab_rules.is_empty()
        && file.qat.is_none()
        && kept.is_empty()
    {
        return;
    }
    open(out, depth, "RibbonRoot", &[], false);
    if !file.ribbon_panels.is_empty() {
        open(out, depth + 1, "RibbonPanelSourceCollection", &[], false);
        for panel in &file.ribbon_panels {
            write_ribbon_panel(out, panel, depth + 2);
        }
        close(out, depth + 1, "RibbonPanelSourceCollection");
    }
    if !file.ribbon_tabs.is_empty() {
        open(out, depth + 1, "RibbonTabSourceCollection", &[], false);
        for tab in &file.ribbon_tabs {
            write_ribbon_tab(out, tab, depth + 2);
        }
        close(out, depth + 1, "RibbonTabSourceCollection");
    }
    if !file.tab_rules.is_empty() {
        open(out, depth + 1, "RibbonTabSelectors", &[], false);
        for rule in &file.tab_rules {
            open(
                out,
                depth + 2,
                "RibbonTabSelector",
                &[
                    ("Rule", rule.rule.key().to_string()),
                    ("Tabs", rule.tabs.join(",")),
                ],
                true,
            );
        }
        close(out, depth + 1, "RibbonTabSelectors");
    }
    if let Some(qat) = &file.qat {
        open(out, depth + 1, "QuickAccessToolbarRoot", &[], false);
        open(
            out,
            depth + 2,
            "QuickAccessToolbar",
            &[("UID", "QAT".into())],
            false,
        );
        text_element(out, depth + 3, "Name", "Quick Access Toolbar");
        write_toolbar_items(out, &qat.items, depth + 3);
        close(out, depth + 2, "QuickAccessToolbar");
        close(out, depth + 1, "QuickAccessToolbarRoot");
    }
    write_kept(out, kept, depth + 1);
    close(out, depth, "RibbonRoot");
}

fn write_ribbon_panel(out: &mut String, panel: &RibbonPanelDef, depth: usize) {
    let mut attrs = vec![("UID", panel.alias.clone()), ("Text", panel.title.clone())];
    if !panel.keytip.is_empty() {
        attrs.push(("KeyTip", panel.keytip.clone()));
    }
    if let Some(command) = &panel.launcher {
        attrs.push(("OcsLauncher", command.clone()));
    }
    for (name, value) in [
        ("OcsLauncherText", &panel.launcher_label),
        ("OcsLauncherAnchor", &panel.launcher_anchor),
        ("OcsLauncherKeyTip", &panel.launcher_keytip),
        ("OcsSlideId", &panel.slide_id),
    ] {
        if !value.is_empty() {
            attrs.push((name, value.clone()));
        }
    }
    if panel.deleted {
        attrs.push(("OcsDeleted", "1".to_string()));
    }
    open(out, depth, "RibbonPanelSource", &attrs, false);
    text_element(out, depth + 1, "Name", panel.tree_title());
    for (index, row) in panel.rows.iter().enumerate() {
        if panel.slideout_from == Some(index) {
            open(out, depth + 1, "RibbonPanelBreak", &[], true);
        }
        write_panel_row(out, row, depth + 1);
    }
    if panel
        .slideout_from
        .is_some_and(|from| from >= panel.rows.len())
    {
        open(out, depth + 1, "RibbonPanelBreak", &[], true);
    }
    write_kept(out, &panel.extra, depth + 1);
    close(out, depth, "RibbonPanelSource");
}

/// A ribbon button: its command, its own text and its style.
fn ribbon_button(tool: &Tool, style: Option<&str>) -> Vec<(&'static str, String)> {
    let mut attrs = vec![("MenuMacroID", tool.cmd.clone())];
    if !tool.label.is_empty() {
        attrs.push(("Text", tool.label.clone()));
    }
    if !tool.keytip.is_empty() {
        attrs.push(("KeyTip", tool.keytip.clone()));
    }
    if !tool.ribbon_id.is_empty() {
        attrs.push(("OcsId", tool.ribbon_id.clone()));
    }
    if let Some(style) = style {
        attrs.push(("ButtonStyle", style.to_string()));
    }
    attrs
}

/// A ribbon button, or a toggle button with its state.
fn write_ribbon_button(out: &mut String, depth: usize, tool: &Tool, style: Option<&str>) {
    let attrs = ribbon_button(tool, style);
    match &tool.toggle {
        None => open(out, depth, "RibbonCommandButton", &attrs, true),
        Some(state) => {
            open(out, depth, "RibbonToggleButton", &attrs, false);
            text_element(out, depth + 1, "State", state);
            close(out, depth, "RibbonToggleButton");
        }
    }
}

fn write_panel_row(out: &mut String, row: &PanelRow, depth: usize) {
    let attrs = if row.title.is_empty() {
        Vec::new()
    } else {
        vec![("OcsTitle", row.title.clone())]
    };
    open(out, depth, "RibbonRow", &attrs, row.items.is_empty());
    if row.items.is_empty() {
        return;
    }
    for item in &row.items {
        match item {
            PanelItem::Button { tool, style } => {
                write_ribbon_button(out, depth + 1, tool, Some(style.key()))
            }
            PanelItem::Split(split) => {
                let mut attrs = vec![
                    ("ButtonStyle", split.style.key().to_string()),
                    ("Behavior", split.behavior.key().to_string()),
                ];
                if !split.title.is_empty() {
                    attrs.push(("Text", split.title.clone()));
                }
                if !split.keytip.is_empty() {
                    attrs.push(("KeyTip", split.keytip.clone()));
                }
                // The ribbon's own split buttons keep their name, their
                // picture and the command their face starts with.
                // A name the reader makes up (`<panel>.split-<command>`)
                // is not written.
                if !split.id.is_empty() && !split.id.contains(".split-") {
                    attrs.push(("OcsId", split.id.clone()));
                }
                if let Some(image) = &split.image {
                    attrs.push(("OcsImage", image.to_attr()));
                }
                if !split.default.is_empty() {
                    attrs.push(("OcsDefault", split.default.clone()));
                }
                open(
                    out,
                    depth + 1,
                    "RibbonSplitButton",
                    &attrs,
                    split.tools.is_empty(),
                );
                if !split.tools.is_empty() {
                    for (index, tool) in split.tools.iter().enumerate() {
                        if split.breaks.contains(&index) {
                            open(
                                out,
                                depth + 2,
                                "RibbonSeparator",
                                &[("SeparatorStyle", "Line".into())],
                                true,
                            );
                        }
                        write_ribbon_button(out, depth + 2, tool, None);
                    }
                    close(out, depth + 1, "RibbonSplitButton");
                }
            }
            PanelItem::Separator | PanelItem::Spacer => {
                let style = if *item == PanelItem::Spacer {
                    "Spacer"
                } else {
                    "Line"
                };
                open(
                    out,
                    depth + 1,
                    "RibbonSeparator",
                    &[("SeparatorStyle", style.into())],
                    true,
                )
            }
            PanelItem::Control {
                kind,
                keytip,
                part_keytip,
                width,
            } => {
                let mut attrs = vec![("Id", control_name(*kind).to_string())];
                for (name, value) in [("KeyTip", keytip), ("OcsPartKeyTip", part_keytip)] {
                    if !value.is_empty() {
                        attrs.push((name, value.clone()));
                    }
                }
                for (name, value) in [("MinWidth", width.min), ("MaxWidth", width.max)] {
                    if let Some(value) = value {
                        attrs.push((name, value.to_string()));
                    }
                }
                open(out, depth + 1, "RibbonControl", &attrs, true)
            }
            PanelItem::SubPanel(rows) => {
                let mut attrs = Vec::new();
                if !rows.top_justify {
                    attrs.push(("TopJustify", "false".to_string()));
                }
                open(out, depth + 1, "RibbonRowPanel", &attrs, rows.is_empty());
                if !rows.is_empty() {
                    for sub in rows {
                        write_panel_row(out, sub, depth + 2);
                    }
                    close(out, depth + 1, "RibbonRowPanel");
                }
            }
            PanelItem::Kept(raw) => write_kept(out, std::slice::from_ref(raw), depth + 1),
        }
    }
    close(out, depth, "RibbonRow");
}

fn write_ribbon_tab(out: &mut String, tab: &RibbonTabDef, depth: usize) {
    let mut attrs = vec![("UID", tab.alias.clone()), ("Text", tab.title.clone())];
    if !tab.keytip.is_empty() {
        attrs.push(("KeyTip", tab.keytip.clone()));
    }
    if tab.deleted {
        attrs.push(("OcsDeleted", "1".to_string()));
    }
    open(out, depth, "RibbonTabSource", &attrs, false);
    text_element(out, depth + 1, "Name", tab.tree_title());
    for alias in &tab.panels {
        let mut attrs = vec![("PanelId", alias.clone())];
        if let Some(key) = tab.collapse_of(alias).key() {
            attrs.push(("ResizeStyle", key.to_string()));
        }
        open(out, depth + 1, "RibbonPanelSourceReference", &attrs, true);
    }
    write_kept(out, &tab.extra, depth + 1);
    close(out, depth, "RibbonTabSource");
}

/// `OcsKnown="a|b|c"`: what a list knew of when it was written; nothing
/// when it keeps none.
fn known_attr(ids: &[String]) -> Vec<(&'static str, String)> {
    if ids.is_empty() {
        Vec::new()
    } else {
        vec![("OcsKnown", ids.join("|"))]
    }
}
