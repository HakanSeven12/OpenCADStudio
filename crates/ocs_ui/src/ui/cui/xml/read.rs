//! Reading a `CustSection` into the model.

use std::collections::{HashMap, HashSet};

use super::names::{
    cli_command, control_from_name, is_shortcut_menu_alias, toggle_command, KeyCombo, LIST_BUTTONS,
    OPTION_LISTS,
};
use super::{attr, child_text, yes, CuiError, Node, Reader};
use crate::ui::cui::command::CommandDef;
use crate::ui::cui::ids::shortcut_menu_id;
use crate::ui::cui::lisp::LispFile;
use crate::ui::cui::object_props::Which;
use crate::ui::cui::ribbon::{
    ButtonStyle, Collapse, PanelItem, PanelRow, RibbonPanelDef, RibbonTabDef, SplitBehavior,
    SplitDef, SubRows,
};
use crate::ui::cui::{
    workspace, Accelerator, ButtonSize, CuiFile, Flyout, Image, Menu, MenuItem, PanelState, QatDef,
    Tool, Toolbar, ToolbarItem, ToolbarPos, Tristate, Workspace, WorkspaceToolbar, WsListEntry,
    WsPanel, WsQat, WsRef, WsStack,
};

/// The deepest chain of submenus followed; a file whose menus refer to
/// each other in a ring stops there.
const MAX_SUBMENU_DEPTH: usize = 16;

/// What is gathered while reading, before the parts are put together.
#[derive(Default)]
struct Gathered<'a, 'input> {
    menus: Vec<Node<'a, 'input>>,
    /// Each workspace's menu-bar menus, by `UID`, in order.
    workspace_menus: Vec<String>,
    any_workspace_menus: bool,
    workspaces: Vec<Node<'a, 'input>>,
    accelerators: Vec<Node<'a, 'input>>,
}

impl<'a, 'input> Reader<'a, 'input> {
    pub(super) fn file(&self, root: Node<'a, 'input>) -> Result<CuiFile, CuiError> {
        if !root.has_tag_name("CustSection") {
            return Err(self.error(root, "not a customization file"));
        }
        let mut file = CuiFile::default();
        let mut got = Gathered::default();
        for node in elements(root) {
            match node.tag_name().name() {
                // Written anew.
                "FileVersion" => {}
                "Header" => self.header(node, &mut file, &mut got),
                "MenuGroup" => {
                    file.group = attr(node, "Name").to_string();
                    self.menu_group(node, &mut file, &mut got)?;
                }
                _ => file.extra.push(self.raw(node)),
            }
        }
        // Toolbars are referred to by alias, workspaces by UID.
        let toolbar_alias: HashMap<String, String> = root
            .descendants()
            .filter(|n| {
                n.has_tag_name("Toolbar")
                    && n.parent().is_some_and(|p| p.has_tag_name("ToolbarRoot"))
            })
            .filter_map(|n| {
                let uid = attr(n, "UID");
                let alias = child_text(n, "Alias");
                (!uid.is_empty() && !alias.is_empty()).then(|| (uid.to_string(), alias))
            })
            .collect();
        for node in std::mem::take(&mut got.workspaces) {
            let workspace = self.workspace(node, &toolbar_alias, &file.group, &mut got)?;
            file.workspaces.push(workspace);
        }
        self.menus(&mut file, &got)?;
        whole_menu_bars(&mut file);
        // A list that only repeats the workspaces in order says nothing
        // (unless it knows which it left out).
        if file.workspace_known.is_empty()
            && file.workspace_list.as_ref().is_some_and(|list| {
                list.len() == file.workspaces.len()
                    && list
                        .iter()
                        .zip(&file.workspaces)
                        .all(|(e, w)| e.display && e.name == w.name)
            })
        {
            file.workspace_list = None;
        }
        self.shortcut_keys(&mut file, &got);
        read_launchers(&mut file);
        name_places(&mut file);
        Ok(file)
    }

    fn header(&self, node: Node<'a, 'input>, file: &mut CuiFile, got: &mut Gathered<'a, 'input>) {
        for child in elements(node) {
            if child.has_tag_name("WorkspaceRoot") {
                for ws in elements(child) {
                    match ws.tag_name().name() {
                        "Workspace" => got.workspaces.push(ws),
                        "WorkspaceConfigRoot" => {
                            file.workspace_known = known(ws);
                            file.workspace_list = Some(self.workspace_list(ws));
                        }
                        _ => file.extra.push(self.raw(ws)),
                    }
                }
            } else if child.has_tag_name("LSPFiles")
                && elements(child).any(|c| c.has_tag_name("LSPFile"))
            {
                for one in elements(child).filter(|c| c.has_tag_name("LSPFile")) {
                    let path = one.text().unwrap_or_default().trim().to_string();
                    let load = attr(one, "OcsLoad") != "0";
                    let have = file.lisp_files.iter().any(|f| f.is(&path));
                    if !path.is_empty() && !have {
                        file.lisp_files.push(LispFile { path, load });
                    }
                }
            } else {
                file.extra.push(self.raw(child));
            }
        }
    }

    fn menu_group(
        &self,
        node: Node<'a, 'input>,
        file: &mut CuiFile,
        got: &mut Gathered<'a, 'input>,
    ) -> Result<(), CuiError> {
        for child in elements(node) {
            match child.tag_name().name() {
                "MacroGroup" => {
                    // The group commands without one are written under.
                    let group = match attr(child, "Name") {
                        name if name == super::CUSTOM_GROUP => "",
                        name => name,
                    };
                    let mut order = Vec::new();
                    for macro_node in child.children().filter(|c| c.has_tag_name("MenuMacro")) {
                        let command = self.command(macro_node, group)?;
                        order.push(command.id.clone());
                        file.commands.push(command);
                    }
                    // The user's file orders commands of the files below
                    // it too.
                    let listed = attr(child, "OcsOrder");
                    if !listed.trim().is_empty() {
                        order = listed.split_whitespace().map(str::to_string).collect();
                    }
                    file.toolboxes.push(crate::ui::cui::Toolbox {
                        name: group.to_string(),
                        order,
                        was: attr(child, "OcsWas").to_string(),
                        deleted: attr(child, "OcsDeleted") == "1",
                    });
                }
                "MenuRoot" => self.menu_root(child, file, got)?,
                _ => file.extra.push(self.raw(child)),
            }
        }
        Ok(())
    }

    fn command(&self, node: Node<'a, 'input>, group: &str) -> Result<CommandDef, CuiError> {
        let id = self.required(node, "UID")?;
        let Some(m) = node.children().find(|c| c.has_tag_name("Macro")) else {
            return Err(self.error(node, "<MenuMacro> needs a <Macro>"));
        };
        let image = |tag: &str, name: &str| {
            m.children()
                .find(|c| c.has_tag_name(tag))
                .and_then(|c| c.attribute(name))
                .and_then(Image::from_attr)
        };
        let macro_ = child_text(m, "Command");
        // Kept only when it is not the command the macro starts: the
        // name a command of the user's is typed by.
        let cli = child_text(m, "CLICommand").trim().to_string();
        let cli = if cli.eq_ignore_ascii_case(&cli_command(&macro_)) {
            String::new()
        } else {
            cli
        };
        let small = image("Image", "ID").or_else(|| image("SmallImage", "Name"));
        // One picture for both sizes is said once.
        let large = image("LargeImage", "Name").filter(|large| Some(large) != small.as_ref());
        Ok(CommandDef {
            id,
            name: child_text(m, "Name"),
            macro_,
            help: child_text(m, "HelpString"),
            small,
            large,
            group: group.to_string(),
            cli,
        })
    }

    fn menu_root(
        &self,
        node: Node<'a, 'input>,
        file: &mut CuiFile,
        got: &mut Gathered<'a, 'input>,
    ) -> Result<(), CuiError> {
        for root in elements(node) {
            match root.tag_name().name() {
                "PopMenuRoot" => {
                    for menu in elements(root) {
                        if menu.has_tag_name("PopMenu") {
                            got.menus.push(menu);
                        } else {
                            file.extra.push(self.raw(menu));
                        }
                    }
                }
                "ToolbarRoot" => {
                    for toolbar in elements(root) {
                        if toolbar.has_tag_name("Toolbar") {
                            file.toolbars.push(self.toolbar(toolbar)?);
                        } else {
                            file.extra.push(self.raw(toolbar));
                        }
                    }
                }
                "AcceleratorRoot" => got.accelerators.extend(
                    root.children()
                        .filter(|c| c.has_tag_name("MenuAccelerator")),
                ),
                "RibbonRoot" => self.ribbon_root(root, file)?,
                "DoubleClickRoot" => {
                    for action in elements(root) {
                        match double_click(action) {
                            Some(action) => {
                                crate::ui::cui::mouse::put_double_click(
                                    &mut file.double_clicks,
                                    action,
                                );
                            }
                            None => file.extra.push(self.raw(action)),
                        }
                    }
                }
                "MouseButtonRoot" => {
                    for group in elements(root) {
                        if group.has_tag_name("ButtonGroup") {
                            file.mouse_buttons.push(button_group(group));
                        } else {
                            file.extra.push(self.raw(group));
                        }
                    }
                }
                "PropertiesRoot" => self.properties_root(root, file),
                "QuickPropertiesRoot" => self.class_props(root, Which::Quick, file),
                "RolloverTooltipRoot" => self.class_props(root, Which::Rollover, file),
                _ => file.extra.push(self.raw(root)),
            }
        }
        Ok(())
    }

    fn toolbar(&self, node: Node<'a, 'input>) -> Result<Toolbar, CuiError> {
        let alias = child_text(node, "Alias");
        let alias = if alias.trim().is_empty() {
            self.required(node, "UID")?
        } else {
            alias
        };
        // A UID that is the alias too is no ID of its own.
        let uid = match attr(node, "UID").trim() {
            uid if uid.eq_ignore_ascii_case(alias.trim()) => String::new(),
            uid => uid.to_string(),
        };
        Ok(Toolbar {
            alias,
            uid,
            title: child_text(node, "Name"),
            pos: ToolbarPos::from_key(attr(node, "ToolbarOrient")).unwrap_or_default(),
            display: yes(attr(node, "ToolbarVisible")),
            rows: self.num_attr(node, "rows", 1u8)?.max(1),
            x: self.num_attr(node, "xval", 0.0f32)?,
            y: self.num_attr(node, "yval", 0.0f32)?,
            items: self.toolbar_items(node),
            extra: Vec::new(),
            deleted: attr(node, "OcsDeleted") == "1",
        })
    }

    /// The items of a toolbar or of the Quick Access Toolbar.
    fn toolbar_items(&self, parent: Node<'a, 'input>) -> Vec<ToolbarItem> {
        let mut items = Vec::new();
        for node in elements(parent) {
            let item = match node.tag_name().name() {
                // Read by the toolbar.
                "Alias" | "Name" => continue,
                "ToolbarButton" if yes(attr(node, "IsSeparator")) => ToolbarItem::Separator,
                "ToolbarButton" => match place(node, "Name") {
                    Some(tool) => ToolbarItem::Tool(tool),
                    None => ToolbarItem::Kept(self.raw(node)),
                },
                "ToolbarFlyout" => {
                    let image = node
                        .children()
                        .find(|c| c.has_tag_name("Image") || c.has_tag_name("SmallImage"))
                        .and_then(|c| c.attribute("ID").or_else(|| c.attribute("Name")))
                        .and_then(Image::from_attr);
                    ToolbarItem::Flyout(Flyout {
                        id: String::new(),
                        title: child_text(node, "FlyoutName"),
                        target: attr(node, "pTargetAlias").to_string(),
                        own_icon: image.filter(|_| yes(attr(node, "UseOwnIcon"))),
                    })
                }
                "ToolbarControl" => match control_from_name(attr(node, "Control")) {
                    Some(kind) => {
                        ToolbarItem::Control(kind, attr(node, "Width").trim().parse().ok())
                    }
                    None => ToolbarItem::Kept(self.raw(node)),
                },
                _ => ToolbarItem::Kept(self.raw(node)),
            };
            items.push(item);
        }
        items
    }

    fn ribbon_root(&self, node: Node<'a, 'input>, file: &mut CuiFile) -> Result<(), CuiError> {
        for child in elements(node) {
            match child.tag_name().name() {
                "RibbonPanelSourceCollection" => {
                    for panel in elements(child) {
                        if panel.has_tag_name("RibbonPanelSource") {
                            file.ribbon_panels.push(self.ribbon_panel(panel)?);
                        } else {
                            file.extra.push(self.raw(panel));
                        }
                    }
                }
                "RibbonTabSourceCollection" => {
                    for tab in elements(child) {
                        if tab.has_tag_name("RibbonTabSource") {
                            file.ribbon_tabs.push(self.ribbon_tab(tab)?);
                        } else {
                            file.extra.push(self.raw(tab));
                        }
                    }
                }
                "RibbonTabSelectors" => {
                    for selector in elements(child) {
                        if !selector.has_tag_name("RibbonTabSelector") {
                            continue;
                        }
                        let rule =
                            crate::ui::cui::ribbon::ContextRule::from_key(attr(selector, "Rule"));
                        let tabs = attr(selector, "Tabs")
                            .split([',', ' ', ';'])
                            .map(str::trim)
                            .filter(|alias| !alias.is_empty())
                            .map(str::to_string)
                            .collect();
                        file.tab_rules
                            .push(crate::ui::cui::ribbon::TabRule { rule, tabs });
                    }
                }
                "QuickAccessToolbarRoot" => {
                    if let Some(qat) = child
                        .children()
                        .find(|c| c.has_tag_name("QuickAccessToolbar"))
                    {
                        file.qat = Some(QatDef {
                            items: self.toolbar_items(qat),
                        });
                    }
                }
                _ => file.extra.push(self.raw(child)),
            }
        }
        Ok(())
    }

    fn ribbon_panel(&self, node: Node<'a, 'input>) -> Result<RibbonPanelDef, CuiError> {
        let (title, tree_name) = label_and_name(node);
        let mut panel = RibbonPanelDef {
            alias: self.required(node, "UID")?,
            title,
            tree_name,
            launcher: node
                .attribute("OcsLauncher")
                .map(str::trim)
                .filter(|command| !command.is_empty())
                .map(str::to_string),
            keytip: attr(node, "KeyTip").to_string(),
            launcher_label: attr(node, "OcsLauncherText").to_string(),
            launcher_anchor: attr(node, "OcsLauncherAnchor").to_string(),
            launcher_keytip: attr(node, "OcsLauncherKeyTip").to_string(),
            slide_id: attr(node, "OcsSlideId").to_string(),
            deleted: attr(node, "OcsDeleted") == "1",
            ..RibbonPanelDef::default()
        };
        for child in elements(node) {
            match child.tag_name().name() {
                "Name" => {}
                "RibbonRow" => panel.rows.push(self.panel_row(child)?),
                "RibbonPanelBreak" => {
                    if panel.slideout_from.is_none() {
                        panel.slideout_from = Some(panel.rows.len());
                    }
                }
                _ => panel.extra.push(self.raw(child)),
            }
        }
        Ok(panel)
    }

    fn panel_row(&self, node: Node<'a, 'input>) -> Result<PanelRow, CuiError> {
        let mut row = PanelRow {
            title: attr(node, "OcsTitle").to_string(),
            ..PanelRow::default()
        };
        for child in elements(node) {
            let item = match child.tag_name().name() {
                "RibbonCommandButton" | "RibbonToggleButton" | "RibbonButton" => {
                    match ribbon_tool(child) {
                        Some(tool) => PanelItem::Button {
                            tool,
                            style: style_attr(child),
                        },
                        None => PanelItem::Kept(self.raw(child)),
                    }
                }
                "RibbonSplitButton" => {
                    // One OCS does not know is no reason to refuse the file.
                    let behavior =
                        SplitBehavior::from_key(attr(child, "Behavior")).unwrap_or_default();
                    let mut split = SplitDef {
                        id: attr(child, "OcsId").to_string(),
                        title: attr(child, "Text").to_string(),
                        style: style_attr(child),
                        behavior,
                        image: Image::from_attr(attr(child, "OcsImage")),
                        default: attr(child, "OcsDefault").to_string(),
                        keytip: attr(child, "KeyTip").to_string(),
                        ..SplitDef::default()
                    };
                    for entry in elements(child) {
                        match entry.tag_name().name() {
                            "RibbonCommandButton" | "RibbonToggleButton" => {
                                split.tools.extend(ribbon_tool(entry))
                            }
                            "RibbonSeparator" => split.breaks.push(split.tools.len()),
                            _ => {}
                        }
                    }
                    PanelItem::Split(split)
                }
                "RibbonDataBoundDropDown" => match option_list(child) {
                    Some(split) => PanelItem::Split(split),
                    None => PanelItem::Kept(self.raw(child)),
                },
                "RibbonSeparator"
                    if attr(child, "SeparatorStyle")
                        .trim()
                        .eq_ignore_ascii_case("spacer") =>
                {
                    PanelItem::Spacer
                }
                "RibbonSeparator" => PanelItem::Separator,
                "RibbonControl" | "RibbonGalleryControl" => {
                    match control_from_name(attr(child, "Id")) {
                        Some(kind) => PanelItem::Control {
                            kind,
                            keytip: attr(child, "KeyTip").to_string(),
                            part_keytip: attr(child, "OcsPartKeyTip").to_string(),
                            width: crate::ui::cui::ribbon::ControlWidth {
                                min: attr(child, "MinWidth").trim().parse().ok(),
                                max: attr(child, "MaxWidth").trim().parse().ok(),
                            },
                        },
                        None => match list_button(child) {
                            Some((tool, style)) => PanelItem::Button { tool, style },
                            None => PanelItem::Kept(self.raw(child)),
                        },
                    }
                }
                "RibbonRowPanel" => {
                    let mut rows = Vec::new();
                    for sub in child.children().filter(|c| c.has_tag_name("RibbonRow")) {
                        rows.push(self.panel_row(sub)?);
                    }
                    PanelItem::SubPanel(SubRows {
                        rows,
                        top_justify: !attr(child, "TopJustify")
                            .trim()
                            .eq_ignore_ascii_case("false"),
                    })
                }
                _ => PanelItem::Kept(self.raw(child)),
            };
            row.items.push(item);
        }
        Ok(row)
    }

    fn ribbon_tab(&self, node: Node<'a, 'input>) -> Result<RibbonTabDef, CuiError> {
        let (title, tree_name) = label_and_name(node);
        let mut tab = RibbonTabDef {
            alias: self.required(node, "UID")?,
            title,
            tree_name,
            keytip: attr(node, "KeyTip").to_string(),
            deleted: attr(node, "OcsDeleted") == "1",
            ..RibbonTabDef::default()
        };
        for child in elements(node) {
            match child.tag_name().name() {
                "Name" => {}
                "RibbonPanelSourceReference" => {
                    let alias = self.required(child, "PanelId")?;
                    let how = Collapse::from_key(attr(child, "ResizeStyle"));
                    tab.set_collapse(&alias, how);
                    tab.panels.push(alias);
                }
                _ => tab.extra.push(self.raw(child)),
            }
        }
        Ok(tab)
    }

    fn workspace(
        &self,
        node: Node<'a, 'input>,
        toolbar_alias: &HashMap<String, String>,
        group: &str,
        got: &mut Gathered<'a, 'input>,
    ) -> Result<Workspace, CuiError> {
        let name = child_text(node, "Name");
        let name = if name.trim().is_empty() {
            self.required(node, "UID")?
        } else {
            name
        };
        let mut workspace = Workspace {
            name,
            id: attr(node, "UID").to_string(),
            description: child_text(node, "Description"),
            default: yes(attr(node, "DefaultWorkspace")),
            menubar: Tristate::from_key(attr(node, "MenuBar")),
            ..Workspace::default()
        };
        for a in node.attributes() {
            match a.name() {
                "UID" | "MenuBar" | "ToolButtonSize" | "OcsQatPosition" | "DefaultWorkspace" => {}
                other => workspace
                    .attrs
                    .push((other.to_string(), a.value().to_string())),
            }
        }
        if let Some(text) = node.attribute("OcsQatPosition") {
            workspace.qat = WsQat::from_key(text)
                .ok_or_else(|| self.error(node, format!("unknown QAT position: {text}")))?;
        }
        if let Some(size) = node
            .attribute("ToolButtonSize")
            .and_then(ButtonSize::from_key)
        {
            workspace.button_size = size;
        }
        for child in elements(node) {
            match child.tag_name().name() {
                "Name" | "Description" => {}
                "WSPopRoot" => {
                    got.any_workspace_menus = true;
                    workspace.known_menus = known(child);
                    let menus = workspace.menus.get_or_insert_with(Vec::new);
                    for pop in child.children().filter(|c| c.has_tag_name("WSPop")) {
                        let uid = attr(pop, "pUID").to_string();
                        if uid.is_empty() {
                            continue;
                        }
                        if !got.workspace_menus.contains(&uid) {
                            got.workspace_menus.push(uid.clone());
                        }
                        menus.push(WsRef {
                            id: uid,
                            display: shown(attr(pop, "Display")),
                            panels: Vec::new(),
                        });
                    }
                }
                "WSToolbarRoot" => {
                    for bar in child.children().filter(|c| c.has_tag_name("WSToolbar")) {
                        let uid = self.required(bar, "pUID")?;
                        workspace.toolbars.push(WorkspaceToolbar {
                            alias: toolbar_alias.get(&uid).cloned().unwrap_or(uid),
                            display: yes(attr(bar, "Display")),
                            pos: ToolbarPos::from_key(attr(bar, "ToolbarOrient"))
                                .unwrap_or_default(),
                            row: self.num_attr(bar, "dockrow", 0u16)?,
                            offset: self.num_attr(bar, "dockcolumn", 0.0f32)?,
                            x: self.num_attr(bar, "xval", 0.0f32)?,
                            y: self.num_attr(bar, "yval", 0.0f32)?,
                            cols: self.num_attr(bar, "OcsColumns", 0u16)?,
                        });
                    }
                }
                "WSRibbonRoot" => {
                    workspace.known_tabs = known(child);
                    workspace.follows_tabs = yes(attr(child, "OcsFollow"));
                    let tabs = workspace.ribbon_tabs.get_or_insert_with(Vec::new);
                    for tab in child
                        .children()
                        .filter(|c| c.has_tag_name("WSRibbonTabSourceReference"))
                    {
                        let mut panels = Vec::new();
                        for panel in tab
                            .children()
                            .filter(|c| c.has_tag_name("WSRibbonPanelSourceReference"))
                        {
                            panels.push(WsRef {
                                id: self.required(panel, "PanelId")?,
                                display: ref_shown(panel),
                                panels: Vec::new(),
                            });
                        }
                        tabs.push(WsRef {
                            id: self.required(tab, "TabId")?,
                            display: ref_shown(tab),
                            panels,
                        });
                    }
                }
                "WSESWRoot" => {
                    for panel in elements(child) {
                        match panel.tag_name().name() {
                            "WSESW" if attr(panel, "ClassName").eq_ignore_ascii_case("RIBBON") => {
                                workspace.ribbon = Tristate::from_key(attr(panel, "Display"));
                            }
                            "WSESW" => workspace.panels.push(ws_panel(panel)),
                            "WSESWStack" => workspace.stacks.push(WsStack {
                                id: attr(panel, "StackId").to_string(),
                                active: attr(panel, "ActivePanel").to_string(),
                                collapse: attr(panel, "Collapse").to_string(),
                            }),
                            _ => workspace.kept_panels.push(self.raw(panel)),
                        }
                    }
                }
                "WSOnSwitchRoot" => {
                    for entry in child.children().filter(|c| c.has_tag_name("WSOnSwitch")) {
                        if let Some(id) = macro_ref(entry) {
                            let id = workspace::command_of_ref(&id, group).to_string();
                            workspace.on_switch.push(id);
                        }
                    }
                }
                _ => workspace.extra.push(self.raw(child)),
            }
        }
        Ok(workspace)
    }

    /// The switch list: the names in order, separators among them.
    fn workspace_list(&self, node: Node<'a, 'input>) -> Vec<WsListEntry> {
        node.children()
            .filter(|c| c.has_tag_name("WorkspaceConfig"))
            .filter_map(|c| {
                let name = child_text(c, "Name");
                (!name.trim().is_empty()).then(|| WsListEntry {
                    name,
                    display: c.attribute("Display").is_none_or(yes),
                })
            })
            .collect()
    }

    /// The pull-down and right-click menus. A menu another one refers to is
    /// its submenu; one a workspace puts on the menu bar, or every other
    /// one when no workspace lists any, is a pull-down menu; the rest are
    /// kept as they are.
    fn menus(&self, file: &mut CuiFile, got: &Gathered<'a, 'input>) -> Result<(), CuiError> {
        let by_uid: HashMap<&str, Node<'a, 'input>> = got
            .menus
            .iter()
            .map(|node| (attr(*node, "UID"), *node))
            .collect();
        let referred: HashSet<&str> = got
            .menus
            .iter()
            .flat_map(|node| node.children().filter(|c| c.has_tag_name("PopMenuRef")))
            .map(|node| attr(node, "pUID"))
            .collect();
        let mut on_bar: Vec<Node<'a, 'input>> = Vec::new();
        if got.any_workspace_menus {
            for uid in &got.workspace_menus {
                if let Some(node) = by_uid.get(uid.as_str()) {
                    on_bar.push(*node);
                }
            }
        }
        for node in &got.menus {
            let uid = attr(*node, "UID");
            if let Some(aliases) = shortcut_aliases(*node) {
                let mut menu = self.menu(*node, &by_uid, 0)?;
                // One fixed alias and the ID made from it: known by the
                // alias. Else by its ID, with all its aliases.
                let single = match aliases.as_slice() {
                    [one]
                        if is_shortcut_menu_alias(one)
                            && (uid.is_empty()
                                || uid.eq_ignore_ascii_case(&shortcut_menu_id(one))) =>
                    {
                        Some(one.to_ascii_uppercase())
                    }
                    _ => None,
                };
                match single {
                    Some(alias) => menu.alias = alias,
                    None => {
                        if !uid.is_empty() {
                            menu.alias = uid.to_string();
                        }
                        menu.aliases = aliases;
                    }
                }
                file.shortcut_menus.push(menu);
            } else if referred.contains(uid) {
                // Read as part of the menu that refers to it.
            } else if !got.any_workspace_menus {
                file.menus.push(self.menu(*node, &by_uid, 0)?);
            } else if !on_bar.iter().any(|n| n == node) {
                file.extra.push(self.raw(*node));
            }
        }
        for node in on_bar {
            file.menus.push(self.menu(node, &by_uid, 0)?);
        }
        Ok(())
    }

    fn menu(
        &self,
        node: Node<'a, 'input>,
        by_uid: &HashMap<&str, Node<'a, 'input>>,
        depth: usize,
    ) -> Result<Menu, CuiError> {
        let mut menu = Menu {
            alias: self.required(node, "UID")?,
            title: child_text(node, "Name"),
            generated: attr(node, "OcsGenerated").to_string(),
            deleted: attr(node, "OcsDeleted") == "1",
            ..Menu::default()
        };
        for child in elements(node) {
            let item = match child.tag_name().name() {
                "Alias" | "Name" => continue,
                // About the menu, not a line of it.
                "Description" => {
                    menu.extra.push(self.raw(child));
                    continue;
                }
                "PopMenuItem" if yes(attr(child, "IsSeparator")) => MenuItem::Separator,
                "PopMenuItem" => match place(child, "NameRef").or_else(|| place(child, "Name")) {
                    Some(tool) => MenuItem::Item(tool),
                    None => MenuItem::Kept(self.raw(child)),
                },
                "PopMenuRef" => match by_uid.get(attr(child, "pUID")) {
                    Some(sub) if depth < MAX_SUBMENU_DEPTH => {
                        MenuItem::Sub(self.menu(*sub, by_uid, depth + 1)?)
                    }
                    _ => MenuItem::Kept(self.raw(child)),
                },
                _ => MenuItem::Kept(self.raw(child)),
            };
            menu.items.push(item);
        }
        Ok(menu)
    }

    /// The commands' keyboard shortcuts; those for one platform only, and
    /// any OCS cannot read, are kept as they are.
    fn shortcut_keys(&self, file: &mut CuiFile, got: &Gathered<'a, 'input>) {
        for node in &got.accelerators {
            let every_platform = node
                .attribute("platform")
                .is_none_or(|p| p.trim().is_empty());
            match accelerator(*node).filter(|_| every_platform) {
                Some((command, key)) => file.accelerators.push(Accelerator { key, command }),
                None => file.extra.push(self.raw(*node)),
            }
        }
    }
}

/// A ribbon button's style. Without one it is small, without text; one OCS
/// does not know shows its text.
fn style_attr(node: Node<'_, '_>) -> ButtonStyle {
    match node.attribute("ButtonStyle") {
        None => ButtonStyle::SmallWithoutText,
        Some(text) => ButtonStyle::from_key(text).unwrap_or(ButtonStyle::SmallWithText),
    }
}

/// The elements in `node`, without the version stamps (`ModifiedRev`)
/// other programs put in each of them.
pub(super) fn elements<'a, 'input: 'a>(node: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    node.children()
        .filter(|c| c.is_element() && !c.has_tag_name("ModifiedRev"))
}

/// Whether a workspace shows the tab or panel `node` refers to: files say
/// it as `Display` or as `Show`.
fn ref_shown(node: Node<'_, '_>) -> bool {
    node.attribute("Display")
        .or_else(|| node.attribute("Show"))
        .is_none_or(shown)
}

/// The command of a panel's `DialogBoxLauncher` and its key tip, when it
/// is one of `commands`.
fn dialog_launcher<'f>(
    raw: &str,
    commands: &'f HashMap<String, String>,
) -> Option<(&'f str, String)> {
    let doc = roxmltree::Document::parse(raw).ok()?;
    let node = doc.root_element();
    let macro_ = commands.get(&attr(node, "CommandID").trim().to_ascii_lowercase())?;
    Some((macro_.as_str(), attr(node, "KeyTip").to_string()))
}

/// Each panel's kept `DialogBoxLauncher` becomes its launcher. One whose
/// command is not in the file stays kept.
fn read_launchers(file: &mut CuiFile) {
    let is_launcher = |raw: &String| super::tag_of(raw) == "DialogBoxLauncher";
    if !file
        .ribbon_panels
        .iter()
        .any(|p| p.extra.iter().any(is_launcher))
    {
        return;
    }
    let commands: HashMap<String, String> = file
        .commands
        .iter()
        .map(|c| (c.id.to_ascii_lowercase(), c.macro_.clone()))
        .collect();
    for panel in &mut file.ribbon_panels {
        if panel.launcher.is_some() {
            continue;
        }
        let Some(at) = panel.extra.iter().position(is_launcher) else {
            continue;
        };
        if let Some((command, keytip)) = dialog_launcher(&panel.extra[at], &commands) {
            panel.launcher = Some(command.trim().to_string());
            panel.launcher_keytip = keytip;
            panel.extra.remove(at);
        }
    }
}

/// A right-click menu's aliases, when `node` is one: it has an alias a
/// right-click menu has, or only aliases a pull-down menu does not
/// (`POP1`…: typed ones).
fn shortcut_aliases(node: Node<'_, '_>) -> Option<Vec<String>> {
    let aliases: Vec<String> = node
        .children()
        .filter(|c| c.has_tag_name("Alias"))
        .filter_map(|c| c.text())
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .collect();
    let pull_down = |a: &String| {
        a.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("POP"))
            && a.len() > 3
            && a[3..].chars().all(|c| c.is_ascii_digit())
            && !is_shortcut_menu_alias(a)
    };
    let shortcut = aliases.iter().any(|a| is_shortcut_menu_alias(a))
        || (!aliases.is_empty() && !aliases.iter().any(pull_down));
    shortcut.then_some(aliases)
}

/// The command and key of a `MenuAccelerator`; a key combination without
/// a key (a user's file taking a command's keys away) gives an empty key.
pub(super) fn accelerator(node: Node<'_, '_>) -> Option<(String, String)> {
    let acc = node.children().find(|c| c.has_tag_name("Accelerator"))?;
    let combo = acc.children().find(|c| c.has_tag_name("KeyCombo"))?;
    let cmd = macro_ref(acc)?;
    let key = combo
        .attribute("AccelChar")
        .or_else(|| combo.attribute("VirtualChar"))
        .map(str::trim)
        .unwrap_or_default();
    if key.is_empty() {
        return Some((cmd, String::new()));
    }
    let text = KeyCombo {
        modifiers: attr(combo, "accKeys").to_string(),
        key: key.to_string(),
    }
    .text();
    Some((cmd, text))
}

/// A workspace that lists every menu, in the file's order, shows the
/// file's menu bar: menus added later show there too. One that says which
/// menus there were when it was written listed them on purpose.
fn whole_menu_bars(file: &mut CuiFile) {
    let all: Vec<&str> = file.menus.iter().map(|m| m.alias.as_str()).collect();
    for workspace in &mut file.workspaces {
        let whole = workspace.menus.as_ref().is_some_and(|menus| {
            workspace.known_menus.is_empty()
                && menus.len() == all.len()
                && menus
                    .iter()
                    .zip(&all)
                    .all(|(m, a)| m.display && m.id.eq_ignore_ascii_case(a))
        });
        if whole {
            workspace.menus = None;
        }
    }
}

/// A `Display` that shows: anything but an explicit no.
fn shown(text: &str) -> bool {
    !matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "0" | "no" | "false" | "off"
    )
}

/// A panel a workspace places (`WSESW`).
fn ws_panel(node: Node<'_, '_>) -> WsPanel {
    let num = |name: &str| {
        node.attribute(name)
            .and_then(|v| v.trim().parse::<f32>().ok())
    };
    let mut panel = WsPanel {
        id: attr(node, "ClassName").to_string(),
        title: child_text(node, "Name"),
        display: Tristate::from_key(attr(node, "Display")),
        state: node.attribute("Orientation").and_then(PanelState::from_key),
        stack: attr(node, "StackId").to_string(),
        order: node
            .attribute("StackZOrder")
            .and_then(|v| v.trim().parse().ok()),
        group: node
            .attribute("OcsGroup")
            .and_then(|v| v.trim().parse().ok()),
        dock_width: num("dockwidth"),
        dock_height: num("dockheight"),
        dock_x: num("dockxval"),
        dock_y: num("dockyval"),
        float_x: num("xval"),
        float_y: num("yval"),
        float_width: num("Width"),
        float_height: num("Height"),
        ..WsPanel::default()
    };
    for a in node.attributes() {
        match a.name() {
            "ClassName" | "Display" | "Orientation" | "StackId" | "StackZOrder" | "OcsGroup"
            | "dockwidth" | "dockheight" | "dockxval" | "dockyval" | "xval" | "yval" | "Width"
            | "Height" => {}
            other => panel.attrs.push((other.to_string(), a.value().to_string())),
        }
    }
    panel
}

/// The command a `<MenuItem><MacroRef MenuMacroID/></MenuItem>` under
/// `node` refers to.
fn macro_ref(node: Node<'_, '_>) -> Option<String> {
    node.children()
        .find(|c| c.has_tag_name("MenuItem"))?
        .children()
        .find(|c| c.has_tag_name("MacroRef"))?
        .attribute("MenuMacroID")
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// A `DoubleClickAction`; `None` for anything else. The kind's own name
/// counts as none, so it shows in the user's language.
fn double_click(node: Node<'_, '_>) -> Option<crate::ui::cui::mouse::DoubleClick> {
    use crate::ui::cui::mouse;
    if !node.has_tag_name("DoubleClickAction") {
        return None;
    }
    let kind = mouse::kind_from_file(attr(node, "DxfName"));
    if kind.is_empty() {
        return None;
    }
    let mut name = child_text(node, "Name").trim().to_string();
    if name.eq_ignore_ascii_case(mouse::kind_name(&kind)) {
        name.clear();
    }
    Some(mouse::DoubleClick {
        name,
        command: macro_ref(node).unwrap_or_default(),
        uid: attr(node, "UID").to_string(),
        kind,
    })
}

/// A `ButtonGroup`: a button without a command is an empty place.
fn button_group(node: Node<'_, '_>) -> crate::ui::cui::mouse::ButtonGroup {
    use crate::ui::cui::mouse;
    mouse::ButtonGroup {
        alias: child_text(node, "Alias").trim().to_string(),
        uid: attr(node, "UID").to_string(),
        slots: elements(node)
            .filter(|item| item.has_tag_name("ButtonItem"))
            .map(|item| {
                let command = macro_ref(item).unwrap_or_default();
                mouse::ButtonSlot {
                    inherit: command.is_empty() && attr(item, "OcsInherit") == "true",
                    command,
                    uid: attr(item, "UID").to_string(),
                }
            })
            .collect(),
    }
}

/// A toolbar button or menu item: its command and its own text (`label`
/// names the element holding it). `None` without a command.
fn place(node: Node<'_, '_>, label: &str) -> Option<Tool> {
    let cmd = macro_ref(node)?;
    let label = child_text(node, label);
    Some(Tool {
        title: label.clone(),
        cmd,
        label,
        ..Tool::default()
    })
}

/// The button that stands for a list OCS has a window for instead.
fn list_button(node: Node<'_, '_>) -> Option<(Tool, ButtonStyle)> {
    let id = attr(node, "Id").trim();
    let (_, command, style) = LIST_BUTTONS
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(id))?;
    Some((
        Tool {
            cmd: command.to_string(),
            keytip: attr(node, "KeyTip").to_string(),
            ..Tool::default()
        },
        *style,
    ))
}

/// The split button that stands for a list of a drawing setting's choices.
fn option_list(node: Node<'_, '_>) -> Option<SplitDef> {
    let name = attr(node, "Id").trim();
    let (_, id, commands) = OPTION_LISTS
        .iter()
        .find(|(known, _, _)| known.eq_ignore_ascii_case(name))?;
    let tools = commands.iter().map(|command| Tool {
        cmd: command.to_string(),
        ..Tool::default()
    });
    Some(SplitDef {
        id: id.to_string(),
        tools: tools.collect(),
        style: style_attr(node),
        behavior: SplitBehavior::Follow,
        keytip: attr(node, "KeyTip").to_string(),
        ..SplitDef::default()
    })
}

/// A ribbon button's command and its own text.
fn ribbon_tool(node: Node<'_, '_>) -> Option<Tool> {
    let own = attr(node, "MenuMacroID").trim();
    let cmd = if own.is_empty() {
        toggle_command(attr(node, "Id"))?
    } else {
        own
    };
    // Text that only says what kind of thing it is ("Ribbon Toggle Button -
    // …") is no name: the command's own shows.
    let label = Some(attr(node, "Text"))
        .filter(|text| !own.is_empty() || !text.starts_with("Ribbon "))
        .unwrap_or_default()
        .to_string();
    Some(Tool {
        title: label.clone(),
        cmd: cmd.to_string(),
        label,
        keytip: attr(node, "KeyTip").to_string(),
        ribbon_id: attr(node, "OcsId").to_string(),
        // One named by what it toggles is a button that runs OCS's command.
        toggle: (!own.is_empty() && node.tag_name().name() == "RibbonToggleButton")
            .then(|| child_text(node, "State").trim().to_string()),
        ..Tool::default()
    })
}

/// Give every place its id, from where it is and the command it runs (the
/// file holds none), and drop a label that only repeats its command's
/// name.
fn name_places(file: &mut CuiFile) {
    let names: HashMap<String, String> = file
        .commands
        .iter()
        .map(|c| (c.id.to_ascii_lowercase(), c.name.clone()))
        .collect();
    let own = |tool: &mut Tool| {
        if names
            .get(&tool.cmd.to_ascii_lowercase())
            .is_some_and(|name| *name == tool.label)
        {
            tool.label.clear();
            tool.title.clear();
        }
    };
    let mut taken: HashSet<String> = HashSet::new();
    let mut fresh = |base: String| -> String {
        let mut id = base.clone();
        let mut n = 2;
        while !taken.insert(id.to_ascii_lowercase()) {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    };
    for toolbar in &mut file.toolbars {
        name_toolbar_items(&toolbar.alias, &mut toolbar.items, &mut fresh, &own);
    }
    if let Some(qat) = &mut file.qat {
        name_toolbar_items("qat", &mut qat.items, &mut fresh, &own);
    }
    for menu in file.menus.iter_mut().chain(file.shortcut_menus.iter_mut()) {
        name_menu(menu, &mut fresh, &own);
    }
    for panel in &mut file.ribbon_panels {
        let alias = panel.alias.clone();
        name_rows(&alias, &mut panel.rows, &mut fresh, &own);
    }
}

fn name_toolbar_items(
    alias: &str,
    items: &mut [ToolbarItem],
    fresh: &mut dyn FnMut(String) -> String,
    own: &dyn Fn(&mut Tool),
) {
    for item in items {
        match item {
            ToolbarItem::Tool(tool) => {
                own(tool);
                tool.id = fresh(format!("{alias}.{}", tool.cmd));
            }
            ToolbarItem::Flyout(flyout) => {
                flyout.id = fresh(format!("{alias}.{}", flyout.target));
            }
            _ => {}
        }
    }
}

fn name_menu(menu: &mut Menu, fresh: &mut dyn FnMut(String) -> String, own: &dyn Fn(&mut Tool)) {
    let alias = menu.alias.clone();
    for item in &mut menu.items {
        match item {
            MenuItem::Item(tool) => {
                own(tool);
                tool.id = fresh(format!("{alias}.{}", tool.cmd));
            }
            MenuItem::Sub(sub) => name_menu(sub, fresh, own),
            _ => {}
        }
    }
}

fn name_rows(
    alias: &str,
    rows: &mut [PanelRow],
    fresh: &mut dyn FnMut(String) -> String,
    own: &dyn Fn(&mut Tool),
) {
    for row in rows {
        for item in &mut row.items {
            match item {
                PanelItem::Button { tool, .. } => {
                    own(tool);
                    tool.id = fresh(format!("{alias}.{}", tool.cmd));
                }
                PanelItem::Split(split) => {
                    let first = split
                        .tools
                        .first()
                        .map(|t| t.cmd.clone())
                        .unwrap_or_default();
                    // A split button the file names keeps its name, also
                    // when two panels share it (one gallery on two tabs):
                    // key tips and the last pick go by it.
                    if split.id.is_empty() {
                        split.id = fresh(format!("{alias}.split-{first}"));
                    }
                    for tool in &mut split.tools {
                        own(tool);
                        tool.id = fresh(format!("{alias}.{}", tool.cmd));
                    }
                }
                PanelItem::SubPanel(sub) => name_rows(alias, sub, fresh, own),
                _ => {}
            }
        }
    }
}

/// The IDs an `OcsKnown` attribute lists (`a|b|c`): what a list knew of
/// when it was written.
fn known(node: Node<'_, '_>) -> Vec<String> {
    node.attribute("OcsKnown")
        .unwrap_or_default()
        .split('|')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

/// A ribbon tab's or panel's label (`Text`, the text on the ribbon) and its
/// title in the tree (`<Name>`), empty when it is the label. A missing one
/// is the other.
fn label_and_name(node: Node<'_, '_>) -> (String, String) {
    let name = child_text(node, "Name");
    match node.attribute("Text") {
        Some(text) if name.trim().is_empty() || name == text => (text.to_string(), String::new()),
        Some(text) => (text.to_string(), name),
        None => (name, String::new()),
    }
}
