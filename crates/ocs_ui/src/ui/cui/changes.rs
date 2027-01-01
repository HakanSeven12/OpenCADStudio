//! What the user changed against the main and partial files: the list
//! "Manage your customizations" shows, each change added (not in those
//! files), modified (there, but changed) or removed, with the changes
//! inside it (a menu's items, a workspace's toolbars), and how one goes
//! back.

use super::merge::Cui;
use super::ribbon::{PanelItem, PanelRow, SplitDef};
use super::{object_props, CuiFile, Toolbar};

/// How an element differs from the main and partial files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Not in those files: the user's own, or a loaded file.
    Added,
    /// In them, but changed.
    Modified,
    /// In them, but taken out.
    Removed,
}

/// An element a change is about.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// A loaded partial file, by its group.
    Partial(String),
    /// A LISP file of the user's list, by its path.
    LispFile(String),
    Workspace(String),
    /// The order of the switch list and its separators. Its entries
    /// (`Child`): a workspace taken out (`entries/-key#n`), or one shown or
    /// hidden in it (`display/key`).
    SwitchList,
    Toolbar(String),
    Menu(String),
    ShortcutMenu(String),
    RibbonTab(String),
    RibbonPanel(String),
    /// The tabs shown while a rule holds, by the rule's key.
    TabRule(String),
    Qat,
    Command(String),
    /// What a double-click on an object of that kind runs.
    DoubleClick(String),
    /// What button `.1` of the mouse button group with alias `.0` runs.
    MouseButton(String, usize),
    /// The properties shown of a kind of object; `ALL`: those shown or not
    /// at every kind.
    ObjectProps(String),
    /// The keyboard shortcuts of a command, by its id.
    Keys(String),
    /// A toolbox of the Available tools: added, renamed, reordered or
    /// removed (by the name it has in the user's file).
    Toolbox(String),
    /// A change inside an element: one of its entries (a menu's item, a
    /// workspace's toolbar), by `list/key#n`, `list/-key#n` when removed.
    Child(Box<Part>, String),
}

/// The headings the list is grouped under, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Files,
    Lisp,
    Workspaces,
    Toolbars,
    Menus,
    ShortcutMenus,
    Ribbon,
    Qat,
    Commands,
    Mouse,
    ObjectProps,
    Keys,
}

impl Part {
    pub fn category(&self) -> Category {
        match self {
            Part::Partial(_) => Category::Files,
            Part::LispFile(_) => Category::Lisp,
            Part::Workspace(_) | Part::SwitchList => Category::Workspaces,
            Part::Toolbar(_) => Category::Toolbars,
            Part::Menu(_) => Category::Menus,
            Part::ShortcutMenu(_) => Category::ShortcutMenus,
            Part::RibbonTab(_) | Part::RibbonPanel(_) | Part::TabRule(_) => Category::Ribbon,
            Part::Qat => Category::Qat,
            Part::Command(_) | Part::Toolbox(_) => Category::Commands,
            Part::DoubleClick(_) | Part::MouseButton(..) => Category::Mouse,
            Part::ObjectProps(_) => Category::ObjectProps,
            Part::Keys(_) => Category::Keys,
            Part::Child(parent, _) => parent.category(),
        }
    }
}

/// One change: what, its name, how, and its properties.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub part: Part,
    pub title: String,
    pub kind: Kind,
    /// Only where it starts out moved (a toolbar's place): hidden unless
    /// positional changes are shown.
    pub positional: bool,
    /// Its properties: a name, the value before (`None` when added), and
    /// the value now.
    pub props: Vec<Prop>,
    /// The list of its parent's it is in, when the parent has more than
    /// one (a workspace's Menus, Toolbars, …): the heading it shows under.
    pub heading: Option<&'static str>,
    /// The changes inside it.
    pub children: Vec<Change>,
}

/// A property of a changed element.
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    /// Its label's key, or `attr:<name>` for an attribute OCS keeps as it
    /// is.
    pub name: std::borrow::Cow<'static, str>,
    pub before: Option<String>,
    pub now: String,
}

impl Prop {
    /// Whether the value differs from before (or is new).
    pub fn changed(&self) -> bool {
        self.before.as_ref() != Some(&self.now)
    }
}

/// The changes, grouped by category, by name within each.
pub fn changes(cui: &Cui) -> Vec<Change> {
    let (base, user) = (cui.below_user(), cui.user());
    let mut out = Vec::new();
    file_changes(cui, &mut out);
    lisp_changes(user, &mut out);
    workspace_changes(base, user, &mut out);
    toolbar_and_menu_changes(base, user, &mut out);
    ribbon_changes(base, user, &mut out);
    toolbox_changes(cui, &mut out);
    command_changes(cui, &mut out);
    mouse_changes(cui, &mut out);
    object_props::changes(cui, &mut out);
    key_changes(cui, &mut out);
    for change in &mut out {
        change.children = children(cui, &change.part);
        // Changed only by where things stand: its own place (a toolbar's),
        // its order, or entries moved or placed elsewhere inside it.
        let all_moved = change.children.iter().all(|c| c.positional);
        let unchanged = change
            .props
            .iter()
            .all(|p| p.before.as_deref() == Some(p.now.as_str()));
        change.positional = change.kind == Kind::Modified
            && all_moved
            && (change.positional
                || only_positional(&change.props)
                || (unchanged && !change.children.is_empty()));
    }
    out.sort_by(|a, b| {
        (a.part.category(), a.title.to_lowercase())
            .cmp(&(b.part.category(), b.title.to_lowercase()))
    });
    out
}

/// The loaded files.
fn file_changes(cui: &Cui, out: &mut Vec<Change>) {
    for partial in cui.partials() {
        out.push(Change {
            part: Part::Partial(partial.group.clone()),
            heading: None,
            children: Vec::new(),
            title: partial.group.clone(),
            kind: Kind::Added,
            positional: false,
            props: vec![prop("prop-name", None, partial.group.clone())],
        });
    }
}

/// The LISP files of the user's list: they have no other.
fn lisp_changes(user: &CuiFile, out: &mut Vec<Change>) {
    for file in &user.lisp_files {
        out.push(Change {
            part: Part::LispFile(file.path.clone()),
            heading: None,
            children: Vec::new(),
            title: super::lisp::name_of(&file.path).to_string(),
            kind: Kind::Added,
            positional: false,
            props: vec![prop("lisp-path", None, file.path.clone())],
        });
    }
}

/// The switch list and the workspaces.
fn workspace_changes(base: &CuiFile, user: &CuiFile, out: &mut Vec<Change>) {
    if let Some(list) = &user.workspace_list {
        let base_list = base.switch_list();
        // The order and the separators, of the workspaces in both lists.
        let in_both = |e: &super::WsListEntry, other: &[super::WsListEntry]| {
            e.is_separator() || other.iter().any(|o| switch_key(o) == switch_key(e))
        };
        let order = |from: &[super::WsListEntry], other: &[super::WsListEntry]| {
            from.iter()
                .filter(|e| in_both(e, other))
                .map(|e| {
                    if e.is_separator() {
                        "|".to_string()
                    } else {
                        super::workspace_title(&e.name)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (before, now) = (order(&base_list, list), order(list, &base_list));
        if before != now {
            out.push(Change {
                part: Part::SwitchList,
                heading: None,
                children: Vec::new(),
                title: crate::tr!("cui", "ws-order"),
                kind: Kind::Modified,
                positional: false,
                props: vec![prop("ws-order", Some(before), now)],
            });
        }
        // A workspace the switch lists now show or hide.
        let yes_no = |on: bool| {
            if on {
                crate::tr!("cui", "ws-shown")
            } else {
                crate::tr!("cui", "ws-hidden")
            }
        };
        for entry in list.iter().filter(|e| !e.is_separator()) {
            let key = switch_key(entry);
            let Some(was) = base_list.iter().find(|e| switch_key(e) == key) else {
                continue;
            };
            if was.display != entry.display {
                out.push(Change {
                    part: Part::Child(Box::new(Part::SwitchList), format!("display/{key}")),
                    heading: None,
                    children: Vec::new(),
                    title: super::workspace_title(&entry.name),
                    kind: Kind::Modified,
                    positional: false,
                    props: vec![
                        prop(
                            "ws-in-list",
                            Some(yes_no(was.display)),
                            yes_no(entry.display),
                        ),
                        prop("ws-prop-name", Some(entry.name.clone()), entry.name.clone()),
                    ],
                });
            }
        }
    }
    // A workspace of the main or a partial file the user's list leaves
    // out (not one renamed: that keeps its ID).
    if let Some(list) = &user.workspace_list {
        let mut count: std::collections::HashMap<String, usize> = Default::default();
        for entry in base.switch_list() {
            let key = switch_key(&entry);
            let n = next(&mut count, &key);
            if entry.is_separator() || list.iter().any(|e| switch_key(e) == key) {
                continue;
            }
            let renamed = base
                .workspaces
                .iter()
                .find(|w| w.name.eq_ignore_ascii_case(&entry.name))
                .is_some_and(|w| {
                    user.workspaces
                        .iter()
                        .any(|u| u.uid().eq_ignore_ascii_case(w.uid()))
                });
            if renamed {
                continue;
            }
            out.push(Change {
                part: Part::Child(Box::new(Part::SwitchList), format!("entries/-{key}#{n}")),
                heading: None,
                children: Vec::new(),
                title: super::workspace_title(&entry.name),
                kind: Kind::Removed,
                positional: false,
                props: vec![prop(
                    "prop-name",
                    Some(entry.name.clone()),
                    entry.name.clone(),
                )],
            });
        }
    }
    for workspace in &user.workspaces {
        let before = base.workspaces.iter().find(|w| {
            w.uid().eq_ignore_ascii_case(workspace.uid())
                || w.name.eq_ignore_ascii_case(&workspace.name)
        });
        if before == Some(workspace) {
            continue;
        }
        out.push(Change {
            part: Part::Workspace(workspace.name.clone()),
            heading: None,
            children: Vec::new(),
            title: super::workspace_title(&workspace.name),
            kind: kind_of(before.is_some()),
            positional: false,
            props: workspace_props(before, workspace),
        });
    }
}

/// Every property of `workspace`, as the Workspaces page shows them, with
/// what they were in the files (`before`, `None` for a workspace of the
/// user's own): the changed ones show in blue.
fn workspace_props(before: Option<&super::Workspace>, workspace: &super::Workspace) -> Vec<Prop> {
    use super::workspace::Tristate;
    use super::ButtonSize;
    let tristate = |t: Tristate| match t {
        Tristate::On => crate::tr!("cui", "ws-on"),
        Tristate::Off => crate::tr!("cui", "ws-off"),
        Tristate::Keep => crate::tr!("cui", "ws-keep"),
    };
    let yes_no = |on: bool| {
        if on {
            crate::tr!("cui", "ws-yes")
        } else {
            crate::tr!("cui", "ws-no")
        }
    };
    let size = |s: ButtonSize| match s {
        ButtonSize::Small => crate::tr!("toolbar", "size-small"),
        ButtonSize::Large => crate::tr!("toolbar", "size-large"),
        ButtonSize::ExtraLarge => crate::tr!("toolbar", "size-extra-large"),
    };
    let one = |name: &'static str, value: &dyn Fn(&super::Workspace) -> String| {
        prop(name, before.map(value), value(workspace))
    };
    let mut props = vec![
        one("ws-prop-name", &|w| w.name.clone()),
        one("ws-prop-description", &|w| w.description.clone()),
        one("ws-prop-id", &|w| w.uid().to_string()),
        one("ws-prop-menubar", &|w| tristate(w.menubar)),
        one("ws-prop-ribbon", &|w| tristate(w.ribbon)),
        one("ws-prop-default", &|w| yes_no(w.default)),
        one("ws-prop-qat", &|w| w.qat.label()),
        one("ws-size", &|w| size(w.button_size)),
        one("ws-on-switch", &|w| w.on_switch.join(", ")),
    ];
    // The attributes OCS keeps without using them.
    let attr = |w: &super::Workspace, name: &str| {
        w.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let mut names: Vec<&String> = workspace.attrs.iter().map(|(n, _)| n).collect();
    if let Some(was) = before {
        names.extend(was.attrs.iter().map(|(n, _)| n));
    }
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    for name in names {
        props.push(Prop {
            name: format!("attr:{name}").into(),
            before: before.map(|w| attr(w, name)),
            now: attr(workspace, name),
        });
    }
    props
}

/// The toolbars, the menus, the right-click menus and the Quick Access
/// Toolbar.
fn toolbar_and_menu_changes(base: &CuiFile, user: &CuiFile, out: &mut Vec<Change>) {
    for toolbar in &user.toolbars {
        let before = base.toolbar(&toolbar.alias);
        if before == Some(toolbar) {
            continue;
        }
        let Some((toolbar, kind)) = shown_as(toolbar, before, toolbar.deleted) else {
            continue;
        };
        out.push(Change {
            part: Part::Toolbar(toolbar.alias.clone()),
            heading: None,
            children: Vec::new(),
            title: crate::ui::toolbars::button::title(&toolbar.title),
            kind,
            positional: before.is_some_and(|before| only_moved(before, toolbar)),
            props: toolbar_props(before, toolbar),
        });
    }
    for (list, base_list, part) in [
        (&user.menus, &base.menus, Part::Menu as fn(String) -> Part),
        (
            &user.shortcut_menus,
            &base.shortcut_menus,
            Part::ShortcutMenu,
        ),
    ] {
        for menu in list {
            let before = base_list
                .iter()
                .find(|m| m.alias.eq_ignore_ascii_case(&menu.alias));
            if before == Some(menu) {
                continue;
            }
            // A removed one shows as it was.
            let removed = menu.deleted && before.is_some();
            let menu = if removed {
                before.unwrap_or(menu)
            } else {
                menu
            };
            out.push(Change {
                part: part(menu.alias.clone()),
                heading: None,
                children: Vec::new(),
                title: super::command::plain_name(&menu.title).replace('&', ""),
                kind: if removed {
                    Kind::Removed
                } else {
                    kind_of(before.is_some())
                },
                positional: false,
                props: vec![
                    prop(
                        "prop-title",
                        before.map(|m| m.title.clone()),
                        menu.title.clone(),
                    ),
                    prop(
                        "prop-alias",
                        before.map(|m| m.alias.clone()),
                        menu.alias.clone(),
                    ),
                    prop(
                        "prop-aliases",
                        before.map(|m| m.aliases.join(", ")),
                        menu.aliases.join(", "),
                    ),
                    prop(
                        "manage-entries",
                        before.map(|m| m.items.len().to_string()),
                        menu.items.len().to_string(),
                    ),
                ],
            });
        }
    }
    if let Some(qat) = &user.qat {
        let before = base.qat.as_ref();
        if before != Some(qat) {
            out.push(Change {
                part: Part::Qat,
                heading: None,
                children: Vec::new(),
                title: String::new(),
                kind: kind_of(before.is_some()),
                positional: false,
                props: vec![prop(
                    "manage-entries",
                    before.map(|q| q.items.len().to_string()),
                    qat.items.len().to_string(),
                )],
            });
        }
    }
}

/// The ribbon's tabs and panels.
fn ribbon_changes(base: &CuiFile, user: &CuiFile, out: &mut Vec<Change>) {
    let tab_titles = |tabs: &[String]| -> String {
        tabs.iter()
            .map(|alias| {
                user.ribbon_tab(alias)
                    .or_else(|| base.ribbon_tab(alias))
                    .map_or_else(|| alias.clone(), |t| t.title.clone())
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    for rule in &user.tab_rules {
        let before = base.tab_rule(&rule.rule);
        if before == Some(rule) {
            continue;
        }
        out.push(Change {
            part: Part::TabRule(rule.rule.key().to_string()),
            heading: None,
            children: Vec::new(),
            title: rule.rule.label(),
            kind: kind_of(before.is_some()),
            positional: false,
            props: vec![prop(
                "prop-tabs",
                before.map(|r| tab_titles(&r.tabs)),
                tab_titles(&rule.tabs),
            )],
        });
    }
    for tab in &user.ribbon_tabs {
        let before = base.ribbon_tab(&tab.alias);
        if before == Some(tab) {
            continue;
        }
        let Some((tab, kind)) = shown_as(tab, before, tab.deleted) else {
            continue;
        };
        out.push(Change {
            part: Part::RibbonTab(tab.alias.clone()),
            heading: None,
            children: Vec::new(),
            title: tab.tree_title().to_string(),
            kind,
            positional: false,
            props: vec![
                prop(
                    "prop-label",
                    before.map(|t| t.title.clone()),
                    tab.title.clone(),
                ),
                prop(
                    "prop-title",
                    before.map(|t| t.tree_title().to_string()),
                    tab.tree_title().to_string(),
                ),
                prop(
                    "prop-alias",
                    before.map(|t| t.alias.clone()),
                    tab.alias.clone(),
                ),
                prop(
                    "prop-keytip",
                    before.map(|t| t.keytip.clone()),
                    tab.keytip.clone(),
                ),
                prop(
                    "prop-panels",
                    before.map(|t| panel_titles(base, user, &t.panels)),
                    panel_titles(base, user, &tab.panels),
                ),
            ],
        });
    }
    for panel in &user.ribbon_panels {
        let before = base.ribbon_panel(&panel.alias);
        if before == Some(panel) {
            continue;
        }
        let Some((panel, kind)) = shown_as(panel, before, panel.deleted) else {
            continue;
        };
        out.push(Change {
            part: Part::RibbonPanel(panel.alias.clone()),
            heading: None,
            children: Vec::new(),
            title: panel.tree_title().to_string(),
            kind,
            positional: false,
            props: vec![
                prop(
                    "prop-label",
                    before.map(|p| p.title.clone()),
                    panel.title.clone(),
                ),
                prop(
                    "prop-title",
                    before.map(|p| p.tree_title().to_string()),
                    panel.tree_title().to_string(),
                ),
                prop(
                    "prop-alias",
                    before.map(|p| p.alias.clone()),
                    panel.alias.clone(),
                ),
                prop(
                    "prop-keytip",
                    before.map(|p| p.keytip.clone()),
                    panel.keytip.clone(),
                ),
                prop(
                    "prop-launcher",
                    before.map(|p| p.launcher.clone().unwrap_or_default()),
                    panel.launcher.clone().unwrap_or_default(),
                ),
                prop(
                    "prop-launcher-keytip",
                    before.map(|p| p.launcher_keytip.clone()),
                    panel.launcher_keytip.clone(),
                ),
                prop(
                    "prop-rows",
                    before.map(|p| p.rows.len().to_string()),
                    panel.rows.len().to_string(),
                ),
                prop(
                    "prop-slideout",
                    before.map(|p| slideout(p.slideout_from)),
                    slideout(panel.slideout_from),
                ),
            ],
        });
    }
}

/// How the user's element `now` is listed: one taken out (`deleted`) as it
/// was, and not at all when OCS does not have it any more.
fn shown_as<'c, T>(now: &'c T, before: Option<&'c T>, deleted: bool) -> Option<(&'c T, Kind)> {
    if deleted {
        return before.map(|before| (before, Kind::Removed));
    }
    Some((now, kind_of(before.is_some())))
}

/// The titles of the panels `aliases` names, in order.
fn panel_titles(base: &CuiFile, user: &CuiFile, aliases: &[String]) -> String {
    aliases
        .iter()
        .map(|a| {
            user.ribbon_panel(a)
                .or_else(|| base.ribbon_panel(a))
                .map_or_else(|| a.clone(), |p| p.title.clone())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The row a panel's slideout starts at, counted from 1; empty for none.
fn slideout(from: Option<usize>) -> String {
    from.map(|row| (row + 1).to_string()).unwrap_or_default()
}

/// The toolboxes of the main file the user added, renamed, reordered or
/// removed.
fn toolbox_changes(cui: &Cui, out: &mut Vec<Change>) {
    let below = cui.below_user();
    for toolbox in &cui.user().toolboxes {
        let was = if toolbox.was.is_empty() {
            &toolbox.name
        } else {
            &toolbox.was
        };
        let before = below.toolbox(was);
        let order = |names: &[String]| names.join(", ");
        out.push(Change {
            part: Part::Toolbox(toolbox.name.clone()),
            heading: None,
            children: Vec::new(),
            title: toolbox.name.clone(),
            kind: if toolbox.deleted && before.is_some() {
                Kind::Removed
            } else {
                kind_of(before.is_some())
            },
            positional: false,
            props: vec![
                prop(
                    "prop-name",
                    before.map(|t| t.name.clone()),
                    if toolbox.deleted {
                        String::new()
                    } else {
                        toolbox.name.clone()
                    },
                ),
                prop(
                    "prop-order",
                    before.map(|t| order(&t.order)),
                    order(&toolbox.order),
                ),
            ],
        });
    }
}

/// The double-click actions and mouse buttons the user's file sets.
fn mouse_changes(cui: &Cui, out: &mut Vec<Change>) {
    use super::mouse;
    let (below, user) = (cui.below_user(), cui.user());
    let name = |id: &str| {
        cui.resolved()
            .command(id)
            .map_or_else(|| id.to_string(), super::command::CommandDef::shown_name)
    };
    for action in &user.double_clicks {
        let before = below.double_click(&action.kind);
        let same = |b: &mouse::DoubleClick| b.name == action.name && b.command == action.command;
        if before.is_some_and(same) {
            continue;
        }
        let command = |a: &mouse::DoubleClick| {
            if a.command.is_empty() {
                crate::tr!("cui", "do-nothing")
            } else {
                name(&a.command)
            }
        };
        out.push(Change {
            part: Part::DoubleClick(action.kind.clone()),
            heading: None,
            children: Vec::new(),
            title: format!("{}: {}", crate::tr!("cui", "double-click"), action.title()),
            kind: kind_of(before.is_some()),
            positional: false,
            props: vec![
                prop(
                    "prop-name",
                    before.map(mouse::DoubleClick::title),
                    action.title(),
                ),
                prop("prop-command", before.map(command), command(action)),
                prop(
                    "prop-dxf-name",
                    before.map(|a| mouse::file_kind(&a.kind).to_string()),
                    mouse::file_kind(&action.kind).to_string(),
                ),
            ],
        });
    }
    for group in &user.mouse_buttons {
        for button in mouse::BUTTONS {
            let Some(slot) = group.slot(button) else {
                continue;
            };
            let before = below.mouse_button(&group.alias, button);
            let was = before.map(|s| s.command.as_str()).unwrap_or_default();
            if was.eq_ignore_ascii_case(&slot.command) {
                continue;
            }
            out.push(Change {
                part: Part::MouseButton(group.alias.clone(), button),
                heading: None,
                children: Vec::new(),
                title: format!(
                    "{}: {}",
                    mouse::group_title(&group.alias),
                    mouse::button_title(button)
                ),
                kind: Kind::Modified,
                positional: false,
                props: vec![prop("prop-command", Some(name(was)), name(&slot.command))],
            });
        }
    }
}

/// The commands the user's file gives other keys than the files below.
fn key_changes(cui: &Cui, out: &mut Vec<Change>) {
    let (below, user) = (cui.below_user(), cui.user());
    let mut seen: Vec<String> = Vec::new();
    for accelerator in &user.accelerators {
        let id = accelerator.command.to_ascii_lowercase();
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let id = accelerator.command.as_str();
        let was = below.keys_of(id).join(", ");
        let now = user.keys_of(id).join(", ");
        if was == now {
            continue;
        }
        let title = cui
            .resolved()
            .command(id)
            .map_or_else(|| id.to_string(), |c| super::command::plain_name(&c.name));
        out.push(Change {
            part: Part::Keys(id.to_string()),
            heading: None,
            children: Vec::new(),
            title,
            kind: Kind::Modified,
            positional: false,
            props: vec![prop("node-keyboard", Some(was), now)],
        });
    }
}

fn command_changes(cui: &Cui, out: &mut Vec<Change>) {
    let user = cui.user();
    for command in &user.commands {
        let before = cui
            .base_commands()
            .iter()
            .find(|c| c.id.eq_ignore_ascii_case(&command.id));
        if before == Some(command) {
            continue;
        }
        out.push(Change {
            part: Part::Command(command.id.clone()),
            heading: None,
            children: Vec::new(),
            title: super::command::plain_name(&command.name),
            kind: kind_of(before.is_some()),
            positional: false,
            props: vec![
                prop(
                    "prop-command-name",
                    before.map(|c| c.name.clone()),
                    command.name.clone(),
                ),
                prop(
                    "prop-command",
                    before.map(|c| c.macro_.clone()),
                    command.macro_.clone(),
                ),
                prop(
                    "prop-help",
                    before.map(|c| c.help.clone()),
                    command.help.clone(),
                ),
                prop(
                    "prop-cli",
                    before.map(|c| c.cli.clone()),
                    command.cli.clone(),
                ),
                prop(
                    "prop-toolbox",
                    before.map(|c| c.group.clone()),
                    command.group.clone(),
                ),
                prop(
                    "prop-image-small",
                    before.map(|c| image(&c.small)),
                    image(&command.small),
                ),
                prop(
                    "prop-image-large",
                    before.map(|c| image(&c.large)),
                    image(&command.large),
                ),
                prop(
                    "prop-command-id",
                    before.map(|c| c.id.clone()),
                    command.id.clone(),
                ),
            ],
        });
    }
}

/// `entries` (changes inside an element) in the order they go back: the
/// last first and the deepest first, numbers counted as numbers
/// (`rows/10` after `rows/2`), so one put back moves none still to go.
pub fn revert_order(entries: &mut [&Part]) {
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Bit<'s> {
        Text(&'s str),
        Number(u64),
    }
    fn bits(id: &str) -> Vec<Bit<'_>> {
        let mut out = Vec::new();
        let mut rest = id;
        while !rest.is_empty() {
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            if digits > 0 {
                out.push(Bit::Number(rest[..digits].parse().unwrap_or(u64::MAX)));
                rest = &rest[digits..];
            } else {
                let text = rest
                    .find(|c: char| c.is_ascii_digit())
                    .unwrap_or(rest.len());
                out.push(Bit::Text(&rest[..text]));
                rest = &rest[text..];
            }
        }
        out
    }
    fn path(part: &Part) -> Vec<Vec<Bit<'_>>> {
        match part {
            Part::Child(parent, id) => {
                let mut out = path(parent);
                out.push(bits(id));
                out
            }
            _ => Vec::new(),
        }
    }
    entries.sort_by(|a, b| {
        let (pa, pb) = (path(a), path(b));
        // The element's own key first, so entries of one element stay together.
        let root = |p: &Part| {
            let mut at = p;
            while let Part::Child(parent, _) = at {
                at = parent;
            }
            format!("{at:?}")
        };
        root(b).cmp(&root(a)).then_with(|| pb.cmp(&pa))
    });
}

/// Take out of the user's file what is as the main and partial files
/// (`below`) have it: an element changed back entry by entry, or by hand,
/// is no change any more, and follows its file again. Whether anything
/// went.
pub fn drop_unchanged(user: &mut CuiFile, below: &CuiFile) -> bool {
    /// Those of `list` that are not `as_below`; whether any went.
    fn keep<T>(list: &mut Vec<T>, as_below: impl Fn(&T) -> bool) -> bool {
        let before = list.len();
        list.retain(|one| !as_below(one));
        list.len() != before
    }
    fn in_list<T: PartialEq>(list: &[T], one: &T) -> bool {
        list.contains(one)
    }
    let mut gone = keep(&mut user.toolbars, |t| below.toolbar(&t.alias) == Some(t));
    gone |= keep(&mut user.menus, |m| in_list(&below.menus, m));
    gone |= keep(&mut user.shortcut_menus, |m| {
        in_list(&below.shortcut_menus, m)
    });
    gone |= keep(&mut user.ribbon_tabs, |t| {
        below.ribbon_tab(&t.alias) == Some(t)
    });
    gone |= keep(&mut user.ribbon_panels, |p| {
        below.ribbon_panel(&p.alias) == Some(p)
    });
    gone |= keep(&mut user.tab_rules, |r| below.tab_rule(&r.rule) == Some(r));
    gone |= keep(&mut user.commands, |c| below.command(&c.id) == Some(c));
    gone |= keep(&mut user.double_clicks, |d| {
        let was = below.double_click(&d.kind);
        was.is_some_and(|was| was.name == d.name && was.command == d.command)
    });
    for group in user.mouse_buttons.clone() {
        for button in super::mouse::BUTTONS {
            let was = below.mouse_button(&group.alias, button);
            let was = was.map(|s| s.command.as_str()).unwrap_or_default();
            if group
                .slot(button)
                .is_some_and(|now| now.command.eq_ignore_ascii_case(was))
            {
                super::mouse::drop_slot(&mut user.mouse_buttons, &group.alias, button);
                gone = true;
            }
        }
    }
    if user.qat.is_some() && user.qat == below.qat {
        user.qat = None;
        gone = true;
    }
    gone
}

/// Take the user's change to `part` back out of the user's file: the
/// element is as the main and partial files (`below`) have it again (or
/// gone, when it was the user's own); one entry of it goes back alone. A
/// loaded file is not in the user's file: its caller unloads it.
pub fn revert(user: &mut CuiFile, below: &CuiFile, part: &Part) {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    match part {
        Part::Child(parent, id) => revert_child(user, below, parent, id),
        Part::Partial(_) => {}
        Part::LispFile(path) => user.lisp_files.retain(|f| !f.is(path)),
        Part::Workspace(name) => user.workspaces.retain(|w| !same(&w.name, name)),
        // The files' order and separators again; what the user took out,
        // added or hid stays.
        Part::SwitchList => {
            if let Some(now) = user.workspace_list.as_mut() {
                // Those of a file not loaded any more go.
                now.retain(|e| {
                    let named = |w: &super::Workspace| same(&w.name, &e.name);
                    e.is_separator()
                        || below.workspaces.iter().any(named)
                        || user.workspaces.iter().any(named)
                });
                *now = files_order(now, &below.switch_list());
            }
            plain_list(user, below);
        }
        Part::Toolbar(alias) => user.toolbars.retain(|t| !same(&t.alias, alias)),
        Part::Menu(alias) => user.menus.retain(|m| !same(&m.alias, alias)),
        Part::ShortcutMenu(alias) => user.shortcut_menus.retain(|m| !same(&m.alias, alias)),
        Part::RibbonTab(alias) => user.ribbon_tabs.retain(|t| !same(&t.alias, alias)),
        Part::RibbonPanel(alias) => user.ribbon_panels.retain(|p| !same(&p.alias, alias)),
        Part::TabRule(key) => user.tab_rules.retain(|r| !same(r.rule.key(), key)),
        Part::Qat => user.qat = None,
        Part::Command(id) => user.commands.retain(|c| !same(&c.id, id)),
        Part::Keys(id) => user.accelerators.retain(|a| !same(&a.command, id)),
        Part::Toolbox(name) => user.toolboxes.retain(|t| !same(&t.name, name)),
        Part::DoubleClick(kind) => user.double_clicks.retain(|d| !same(&d.kind, kind)),
        Part::MouseButton(alias, button) => {
            super::mouse::drop_slot(&mut user.mouse_buttons, alias, *button);
        }
        Part::ObjectProps(kind) => object_props::revert_change(user, below, kind),
    }
}

/// The right-click menus of `file` (`shortcut`), or its pull-down menus.
fn menus_of(file: &CuiFile, shortcut: bool) -> &[super::Menu] {
    if shortcut {
        &file.shortcut_menus
    } else {
        &file.menus
    }
}

/// The changes inside the element `part` names: its entries added,
/// changed or taken out, against the main and partial files.
fn children(cui: &Cui, part: &Part) -> Vec<Change> {
    let (below, user) = (cui.below_user(), cui.user());
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    match part {
        Part::Workspace(name) => workspace_children(below, user, part, name),
        Part::Toolbar(alias) => match user.toolbar(alias).filter(|t| !t.deleted) {
            Some(now) => list_children(
                part,
                ("items", None),
                below.toolbar(alias).map_or(&[][..], |t| t.items.as_slice()),
                &now.items,
                toolbar_item_key,
                toolbar_item_title,
                toolbar_item_props,
            ),
            None => Vec::new(),
        },
        Part::Menu(alias) | Part::ShortcutMenu(alias) => {
            let shortcut = matches!(part, Part::ShortcutMenu(_));
            let find = |file: &'_ CuiFile| -> Option<Vec<super::MenuItem>> {
                menus_of(file, shortcut)
                    .iter()
                    .find(|m| same(&m.alias, alias) && !m.deleted)
                    .map(|m| m.items.clone())
            };
            match find(user) {
                Some(now) => list_children(
                    part,
                    ("items", None),
                    &find(below).unwrap_or_default(),
                    &now,
                    menu_item_key,
                    menu_item_title,
                    menu_item_props,
                ),
                None => Vec::new(),
            }
        }
        Part::Qat => match &user.qat {
            Some(now) => list_children(
                part,
                ("items", None),
                below.qat.as_ref().map_or(&[][..], |q| q.items.as_slice()),
                &now.items,
                toolbar_item_key,
                toolbar_item_title,
                toolbar_item_props,
            ),
            None => Vec::new(),
        },
        Part::RibbonTab(alias) => match user.ribbon_tab(alias).filter(|t| !t.deleted) {
            Some(now) => list_children(
                part,
                ("panels", None),
                below
                    .ribbon_tab(alias)
                    .map_or(&[][..], |t| t.panels.as_slice()),
                &now.panels,
                |p| p.to_lowercase(),
                |p| {
                    below
                        .ribbon_panel(p)
                        .or_else(|| user.ribbon_panel(p))
                        .map_or_else(|| p.clone(), |panel| panel.title.clone())
                },
                |b, n| vec![prop("prop-name", b.cloned(), n.clone())],
            ),
            None => Vec::new(),
        },
        Part::RibbonPanel(alias) => match user.ribbon_panel(alias).filter(|p| !p.deleted) {
            Some(now) => row_changes(
                part,
                below
                    .ribbon_panel(alias)
                    .map_or(&[][..], |p| p.rows.as_slice()),
                &now.rows,
            ),
            None => Vec::new(),
        },
        Part::Toolbox(name) => match user.toolboxes.iter().find(|t| same(&t.name, name)) {
            Some(now) => {
                let was = if now.was.is_empty() {
                    &now.name
                } else {
                    &now.was
                };
                let title = |id: &String| {
                    cui.resolved()
                        .command(id)
                        .or_else(|| below.command(id))
                        .map_or_else(|| id.clone(), |c| super::command::plain_name(&c.name))
                };
                list_children(
                    part,
                    ("tools", None),
                    below.toolbox(was).map_or(&[][..], |t| t.order.as_slice()),
                    &now.order,
                    |id| id.to_lowercase(),
                    title,
                    |b, n| vec![prop("prop-name", b.cloned(), n.clone())],
                )
            }
            None => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// The menus, toolbars, panels and tabs of workspace `name` (`part`),
/// `user`'s against `below`'s.
fn workspace_children(below: &CuiFile, user: &CuiFile, part: &Part, name: &str) -> Vec<Change> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let Some(now) = user.workspaces.iter().find(|w| same(&w.name, name)) else {
        return Vec::new();
    };
    let before = below
        .workspaces
        .iter()
        .find(|w| same(w.uid(), now.uid()) || same(&w.name, &now.name));
    let refs = |w: Option<&super::Workspace>, tabs: bool| -> Vec<super::WsRef> {
        w.and_then(|w| {
            if tabs {
                w.ribbon_tabs.clone()
            } else {
                w.menus.clone()
            }
        })
        .unwrap_or_default()
    };
    let menu_title = |id: &str| {
        below.menu(id).or_else(|| user.menu(id)).map_or_else(
            || id.to_string(),
            |m| super::command::plain_name(&m.title).replace('&', ""),
        )
    };
    let tab_title = |id: &str| {
        below
            .ribbon_tab(id)
            .or_else(|| user.ribbon_tab(id))
            .map_or_else(|| id.to_string(), |t| t.title.clone())
    };
    let ref_props = |b: Option<&super::WsRef>, n: &super::WsRef| {
        vec![prop(
            "prop-display",
            b.map(|b| yes_no(b.display)),
            yes_no(n.display),
        )]
    };
    let mut out = list_children(
        part,
        ("menus", Some("ws-menus")),
        &refs(before, false),
        &refs(Some(now), false),
        |r| r.id.to_lowercase(),
        |r| menu_title(&r.id),
        ref_props,
    );
    out.extend(list_children(
        part,
        ("toolbars", Some("ws-toolbars")),
        before.map_or(&[][..], |w| w.toolbars.as_slice()),
        &now.toolbars,
        |t| t.alias.to_lowercase(),
        |t| {
            below
                .toolbar(&t.alias)
                .or_else(|| user.toolbar(&t.alias))
                .map_or_else(
                    || t.alias.clone(),
                    |t| crate::ui::toolbars::button::title(&t.title),
                )
        },
        |b, n| {
            // Its side, and its row and offset there.
            let pos =
                |t: &super::WorkspaceToolbar| format!("{} ({}, {})", t.pos.key(), t.row, t.offset);
            vec![
                prop(
                    "prop-display",
                    b.map(|b| yes_no(b.display)),
                    yes_no(n.display),
                ),
                prop("prop-position", b.map(pos), pos(n)),
                prop("prop-x", b.map(|b| b.x.to_string()), n.x.to_string()),
                prop("prop-y", b.map(|b| b.y.to_string()), n.y.to_string()),
            ]
        },
    ));
    out.extend(list_children(
        part,
        ("panels", Some("ws-panels")),
        before.map_or(&[][..], |w| w.panels.as_slice()),
        &now.panels,
        |p| p.id.to_lowercase(),
        |p| {
            if p.title.trim().is_empty() {
                p.id.clone()
            } else {
                p.title.clone()
            }
        },
        |b, n| {
            let display = |p: &super::WsPanel| format!("{:?}", p.display).to_lowercase();
            let state = |p: &super::WsPanel| {
                p.state
                    .map(|s| format!("{s:?}").to_lowercase())
                    .unwrap_or_default()
            };
            vec![
                prop("prop-display", b.map(display), display(n)),
                prop("ws-state", b.map(state), state(n)),
            ]
        },
    ));
    out.extend(list_children(
        part,
        ("tabs", Some("ws-ribbon")),
        &refs(before, true),
        &refs(Some(now), true),
        |r| r.id.to_lowercase(),
        |r| tab_title(&r.id),
        ref_props,
    ));
    out
}

/// The entries of one list of an element's, `before` against `now`: those
/// added, changed or taken out, in the order they stand (a removed one
/// where it was). `list` names the list in the entries' parts, with the
/// heading it shows under when its element has more than one.
fn list_children<T: PartialEq>(
    parent: &Part,
    (list, heading): (&str, Option<&'static str>),
    before: &[T],
    now: &[T],
    key: impl Fn(&T) -> String,
    title: impl Fn(&T) -> String,
    props: impl Fn(Option<&T>, &T) -> Vec<Prop>,
) -> Vec<Change> {
    let child = |id: String, item: &T, kind: Kind, props: Vec<Prop>| Change {
        part: Part::Child(Box::new(parent.clone()), format!("{list}/{id}")),
        heading,
        children: Vec::new(),
        title: title(item),
        kind,
        positional: false,
        props,
    };
    let mut used = vec![false; before.len()];
    let mut count: std::collections::HashMap<String, usize> = Default::default();
    let moved = moved_entries(before, now, &key);
    // Each entry sorted by where it stands in `before`: a new one after
    // the entry before it.
    let mut rows: Vec<(f64, Change)> = Vec::new();
    let mut at = -1.0_f64;
    for (i, item) in now.iter().enumerate() {
        let k = key(item);
        let n = next(&mut count, &k);
        match (0..before.len()).find(|&j| !used[j] && key(&before[j]) == k) {
            Some(j) => {
                used[j] = true;
                at = j as f64;
                let changed = before[j] != *item;
                if changed || moved[i] {
                    let mut p = if changed {
                        props(Some(&before[j]), item)
                    } else {
                        Vec::new()
                    };
                    if moved[i] {
                        p.push(prop(
                            "prop-place",
                            Some((j + 1).to_string()),
                            (i + 1).to_string(),
                        ));
                    }
                    let mut change = child(format!("{k}#{n}"), item, Kind::Modified, p);
                    // Only moved, or only placed elsewhere (a workspace's
                    // toolbar): shown with the positional changes.
                    change.positional = only_positional(&change.props);
                    rows.push((at, change));
                }
            }
            None => {
                at += 0.001;
                rows.push((
                    at,
                    child(format!("{k}#{n}"), item, Kind::Added, props(None, item)),
                ));
            }
        }
    }
    let mut count: std::collections::HashMap<String, usize> = Default::default();
    for (j, item) in before.iter().enumerate() {
        let k = key(item);
        let n = next(&mut count, &k);
        if !used[j] {
            let p = props(Some(item), item);
            rows.push((j as f64, child(format!("-{k}#{n}"), item, Kind::Removed, p)));
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, change)| change).collect()
}

/// The properties that only say where something stands.
const POSITIONAL_PROPS: [&str; 6] = [
    "prop-place",
    "prop-position",
    "prop-x",
    "prop-y",
    "prop-order",
    "ws-order",
];

/// Whether what changed of `props` is only where things stand, and
/// something did.
fn only_positional(props: &[Prop]) -> bool {
    let mut changed = props
        .iter()
        .filter(|p| p.before.as_deref() != Some(p.now.as_str()))
        .peekable();
    changed.peek().is_some()
        && changed.all(|p| POSITIONAL_PROPS.contains(&p.name.as_ref()) || reordered(p))
}

/// Whether list property `prop` (a tab's panels, a workspace's tabs) holds
/// the same entries as before, in another order.
fn reordered(prop: &Prop) -> bool {
    if !matches!(prop.name.as_ref(), "prop-panels" | "prop-tabs") {
        return false;
    }
    let Some(before) = prop.before.as_deref() else {
        return false;
    };
    fn sorted(list: &str) -> Vec<&str> {
        let mut parts: Vec<&str> = list.split(", ").collect();
        parts.sort_unstable();
        parts
    }
    sorted(before) == sorted(&prop.now)
}

/// Per entry of `now`, whether it moved: of the entries both lists have
/// (matched by key, in turn), those outside the longest run that kept its
/// order. One entry dragged elsewhere is the one that moved, not all
/// those it passed.
fn moved_entries<T>(before: &[T], now: &[T], key: &impl Fn(&T) -> String) -> Vec<bool> {
    let mut used = vec![false; before.len()];
    // Where each entry of `now` stood in `before`.
    let place: Vec<Option<usize>> = now
        .iter()
        .map(|item| {
            let k = key(item);
            let j = (0..before.len()).find(|&j| !used[j] && key(&before[j]) == k)?;
            used[j] = true;
            Some(j)
        })
        .collect();
    let kept: Vec<(usize, usize)> = place
        .iter()
        .enumerate()
        .filter_map(|(i, j)| j.map(|j| (i, j)))
        .collect();
    // The longest increasing run of places, by patience sorting.
    let mut tails: Vec<usize> = Vec::new();
    let mut back: Vec<Option<usize>> = vec![None; kept.len()];
    for (n, &(_, j)) in kept.iter().enumerate() {
        let at = tails.partition_point(|&t| kept[t].1 < j);
        back[n] = at.checked_sub(1).map(|p| tails[p]);
        if at == tails.len() {
            tails.push(n);
        } else {
            tails[at] = n;
        }
    }
    let mut moved = vec![false; now.len()];
    for &(i, _) in &kept {
        moved[i] = true;
    }
    let mut at = tails.last().copied();
    while let Some(n) = at {
        moved[kept[n].0] = false;
        at = back[n];
    }
    moved
}

/// How often `key` came before, counting this one.
fn next(count: &mut std::collections::HashMap<String, usize>, key: &str) -> usize {
    let n = count.entry(key.to_string()).or_insert(0);
    *n += 1;
    *n - 1
}

/// `now` in the order of `files` with its separators: the workspaces only
/// `now` has after the entry before them, as `now` shows or hides them.
fn files_order(
    now: &[super::WsListEntry],
    files: &[super::WsListEntry],
) -> Vec<super::WsListEntry> {
    let find = |list: &[super::WsListEntry], key: &str| {
        list.iter()
            .position(|e| !e.is_separator() && switch_key(e) == key)
    };
    let mut out: Vec<super::WsListEntry> = files
        .iter()
        .filter_map(|e| {
            if e.is_separator() {
                return Some(e.clone());
            }
            find(now, &switch_key(e)).map(|i| now[i].clone())
        })
        .collect();
    for (i, e) in now.iter().enumerate() {
        if e.is_separator() || find(files, &switch_key(e)).is_some() {
            continue;
        }
        let at = now[..i]
            .iter()
            .rev()
            .filter(|p| !p.is_separator())
            .find_map(|p| find(&out, &switch_key(p)).map(|j| j + 1))
            .unwrap_or(out.len());
        out.insert(at, e.clone());
    }
    out
}

/// A user's list that is the files' own again says nothing: it goes, with
/// what it knew of.
fn plain_list(user: &mut CuiFile, below: &CuiFile) {
    if user.workspace_list.as_ref() == Some(&below.switch_list()) {
        user.workspace_list = None;
        user.workspace_known.clear();
    }
}

/// A switch list entry's key: its workspace's name, `|` for a separator.
fn switch_key(entry: &super::WsListEntry) -> String {
    if entry.is_separator() {
        "|".to_string()
    } else {
        entry.name.to_lowercase()
    }
}

/// Put entry `id` (`list/key#n`, `list/-key#n`) of element `parent` back as
/// the main and partial files have it.
fn revert_child(user: &mut CuiFile, below: &CuiFile, parent: &Part, id: &str) {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let Some((list, entry)) = id.split_once('/') else {
        return;
    };
    match parent {
        Part::SwitchList => {
            let was = below.switch_list();
            if let Some(now) = user.workspace_list.as_mut() {
                if list == "display" {
                    let shown = was
                        .iter()
                        .find(|e| switch_key(e) == entry)
                        .map(|e| e.display);
                    if let (Some(shown), Some(e)) =
                        (shown, now.iter_mut().find(|e| switch_key(e) == entry))
                    {
                        e.display = shown;
                    }
                } else {
                    revert_entry(now, &was, entry, switch_key);
                }
            }
            plain_list(user, below);
        }
        Part::Workspace(name) => {
            let Some(now) = user.workspaces.iter_mut().find(|w| same(&w.name, name)) else {
                return;
            };
            let before = below
                .workspaces
                .iter()
                .find(|w| same(w.uid(), now.uid()) || same(&w.name, &now.name));
            match list {
                "menus" | "tabs" => {
                    let pick = |w: &super::Workspace| {
                        if list == "tabs" {
                            w.ribbon_tabs.clone()
                        } else {
                            w.menus.clone()
                        }
                    };
                    let was = before.and_then(pick).unwrap_or_default();
                    let refs = if list == "tabs" {
                        &mut now.ribbon_tabs
                    } else {
                        &mut now.menus
                    };
                    revert_entry(refs.get_or_insert_with(Vec::new), &was, entry, |r| {
                        r.id.to_lowercase()
                    });
                }
                "toolbars" => revert_entry(
                    &mut now.toolbars,
                    before.map_or(&[][..], |w| w.toolbars.as_slice()),
                    entry,
                    |t| t.alias.to_lowercase(),
                ),
                "panels" => revert_entry(
                    &mut now.panels,
                    before.map_or(&[][..], |w| w.panels.as_slice()),
                    entry,
                    |p| p.id.to_lowercase(),
                ),
                _ => {}
            }
        }
        Part::Toolbar(alias) => {
            let was = below
                .toolbar(alias)
                .map(|t| t.items.clone())
                .unwrap_or_default();
            if let Some(now) = user.toolbars.iter_mut().find(|t| same(&t.alias, alias)) {
                revert_entry(&mut now.items, &was, entry, toolbar_item_key);
            }
        }
        Part::Menu(alias) | Part::ShortcutMenu(alias) => {
            let shortcut = matches!(parent, Part::ShortcutMenu(_));
            let list_of = |file: &CuiFile| -> Vec<super::MenuItem> {
                menus_of(file, shortcut)
                    .iter()
                    .find(|m| same(&m.alias, alias))
                    .map(|m| m.items.clone())
                    .unwrap_or_default()
            };
            let was = list_of(below);
            let menus = if shortcut {
                &mut user.shortcut_menus
            } else {
                &mut user.menus
            };
            if let Some(now) = menus.iter_mut().find(|m| same(&m.alias, alias)) {
                revert_entry(&mut now.items, &was, entry, menu_item_key);
            }
        }
        Part::Qat => {
            let was = below
                .qat
                .as_ref()
                .map(|q| q.items.clone())
                .unwrap_or_default();
            if let Some(now) = user.qat.as_mut() {
                revert_entry(&mut now.items, &was, entry, toolbar_item_key);
            }
        }
        Part::RibbonTab(alias) => {
            let was = below
                .ribbon_tab(alias)
                .map(|t| t.panels.clone())
                .unwrap_or_default();
            if let Some(now) = user.ribbon_tabs.iter_mut().find(|t| same(&t.alias, alias)) {
                revert_entry(&mut now.panels, &was, entry, |p| p.to_lowercase());
            }
        }
        Part::Toolbox(name) => {
            let Some(now) = user.toolboxes.iter_mut().find(|t| same(&t.name, name)) else {
                return;
            };
            let was = if now.was.is_empty() {
                now.name.clone()
            } else {
                now.was.clone()
            };
            let order = below
                .toolbox(&was)
                .map(|t| t.order.clone())
                .unwrap_or_default();
            revert_entry(&mut now.order, &order, entry, |id| id.to_lowercase());
        }
        Part::RibbonPanel(_) | Part::Child(..) => revert_panel_child(user, below, parent, id),
        _ => {}
    }
}

/// The rows of a panel or sub-panel, `before` against `now`, matched by
/// where they stand: each changed row with its changed items under it.
fn row_changes(parent: &Part, before: &[PanelRow], now: &[PanelRow]) -> Vec<Change> {
    let row = |id: String, kind: Kind, items: &PanelRow| Change {
        part: Part::Child(Box::new(parent.clone()), format!("rows/{id}")),
        heading: None,
        children: Vec::new(),
        title: crate::tr!("cui", "row"),
        kind,
        positional: false,
        props: vec![prop(
            "prop-name",
            None,
            items
                .items
                .iter()
                .map(panel_item_title)
                .collect::<Vec<_>>()
                .join(", "),
        )],
    };
    // Rows only put in another order: the rows that moved, nothing else.
    let sorted = |rows: &[PanelRow]| {
        let mut keys: Vec<String> = rows.iter().map(row_key).collect();
        keys.sort();
        keys
    };
    if before != now && sorted(before) == sorted(now) {
        let titles = |row: &PanelRow| {
            row.items
                .iter()
                .map(panel_item_title)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut moved = list_children(
            parent,
            ("moved", None),
            before,
            now,
            row_key,
            |_| crate::tr!("cui", "row"),
            |_, _| Vec::new(),
        );
        for change in &mut moved {
            let Part::Child(_, id) = &change.part else {
                continue;
            };
            let found = id
                .strip_prefix("moved/")
                .and_then(|entry| entry.rsplit_once('#'))
                .and_then(|(k, n)| {
                    let n = n.parse::<usize>().ok()?;
                    now.iter().filter(|r| row_key(r) == k).nth(n)
                });
            if let Some(row) = found {
                change.props.insert(0, prop("prop-name", None, titles(row)));
            }
        }
        return moved;
    }
    let mut out = Vec::new();
    for (index, now_row) in now.iter().enumerate() {
        match before.get(index) {
            Some(was) if was == now_row => {}
            Some(was) => {
                let mut change = row(index.to_string(), Kind::Modified, now_row);
                change.props[0].before = Some(
                    was.items
                        .iter()
                        .map(panel_item_title)
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                change.children = item_changes(&change.part, &was.items, &now_row.items);
                // Its items only moved.
                change.positional =
                    !change.children.is_empty() && change.children.iter().all(|c| c.positional);
                out.push(change);
            }
            None => {
                let mut change = row(index.to_string(), Kind::Added, now_row);
                change.children = item_changes(&change.part, &[], &now_row.items);
                out.push(change);
            }
        }
    }
    for (index, was) in before.iter().enumerate().skip(now.len()) {
        out.push(row(format!("-{index}"), Kind::Removed, was));
    }
    out
}

/// A row's key for matching rows put in another order: its whole content.
fn row_key(row: &PanelRow) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{row:?}").hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The items of a panel row, `before` against `now`; a changed sub-panel
/// with its changed rows under it.
fn item_changes(parent: &Part, before: &[PanelItem], now: &[PanelItem]) -> Vec<Change> {
    let mut out = list_children(
        parent,
        ("items", None),
        before,
        now,
        panel_item_key,
        panel_item_title,
        panel_item_props,
    );
    for change in &mut out {
        let Part::Child(_, id) = &change.part else {
            continue;
        };
        let Some(entry) = id.strip_prefix("items/") else {
            continue;
        };
        let rows = |list: &[PanelItem]| -> Vec<PanelRow> {
            match nth_item(list, entry) {
                Some(PanelItem::SubPanel(sub)) => sub.rows.clone(),
                _ => Vec::new(),
            }
        };
        if change.kind != Kind::Removed {
            let part = change.part.clone();
            change.children = row_changes(&part, &rows(before), &rows(now));
        }
    }
    out
}

/// The item `entry` (`key#n`) of `items`.
fn nth_item<'i>(items: &'i [PanelItem], entry: &str) -> Option<&'i PanelItem> {
    let (key, n) = entry.rsplit_once('#')?;
    let n = n.parse::<usize>().ok()?;
    items
        .iter()
        .filter(|item| panel_item_key(item) == key)
        .nth(n)
}

fn panel_item_key(item: &PanelItem) -> String {
    match item {
        PanelItem::Button { tool, .. } => format!("tool:{}", tool_key(tool)),
        PanelItem::Split(split) => format!("split:{}", split.id.to_lowercase()),
        PanelItem::Control { kind, .. } => format!("control:{kind:?}").to_lowercase(),
        PanelItem::SubPanel(_) => "sub".to_string(),
        PanelItem::Separator => "separator".to_string(),
        PanelItem::Spacer => "spacer".to_string(),
        PanelItem::Kept(text) => format!("kept:{text}"),
    }
}

fn panel_item_title(item: &PanelItem) -> String {
    match item {
        PanelItem::Button { tool, .. } => crate::ui::ribbon::tool_label(tool),
        PanelItem::Split(split) => {
            let title = if split.title.trim().is_empty() {
                split
                    .tools
                    .first()
                    .map(crate::ui::ribbon::tool_label)
                    .unwrap_or_default()
            } else {
                crate::ui::toolbars::button::title(&split.title)
            };
            crate::tr!("cui", "item-split", target = title)
        }
        PanelItem::Control { kind, .. } => format!("{kind:?}"),
        PanelItem::SubPanel(_) => crate::tr!("cui", "sub-panel"),
        PanelItem::Separator | PanelItem::Spacer => "———".to_string(),
        PanelItem::Kept(text) => kept_name(text),
    }
}

fn panel_item_props(before: Option<&PanelItem>, now: &PanelItem) -> Vec<Prop> {
    match now {
        PanelItem::Button { tool, style } => {
            let was = match before {
                Some(PanelItem::Button { tool, style }) => Some((tool, style)),
                _ => None,
            };
            let mut out = tool_props(was.map(|w| w.0), tool);
            out.push(prop(
                "prop-style",
                was.map(|w| w.1.key().to_string()),
                style.key().to_string(),
            ));
            out.push(prop(
                "ws-state",
                was.map(|w| w.0.toggle.clone().unwrap_or_default()),
                tool.toggle.clone().unwrap_or_default(),
            ));
            out
        }
        PanelItem::Split(split) => {
            let was = match before {
                Some(PanelItem::Split(split)) => Some(split),
                _ => None,
            };
            let one = |name: &'static str, value: &dyn Fn(&SplitDef) -> String| {
                prop(name, was.map(value), value(split))
            };
            vec![
                one("prop-title", &|s| s.title.clone()),
                one("prop-style", &|s| s.style.key().to_string()),
                one("prop-behavior", &|s| s.behavior.key().to_string()),
                one("prop-image", &|s| image(&s.image)),
                one("prop-keytip", &|s| s.keytip.clone()),
                one("prop-name", &|s| {
                    s.tools
                        .iter()
                        .map(crate::ui::ribbon::tool_label)
                        .collect::<Vec<_>>()
                        .join(", ")
                }),
            ]
        }
        PanelItem::Control {
            keytip,
            part_keytip,
            ..
        } => {
            let was = match before {
                Some(PanelItem::Control {
                    keytip,
                    part_keytip,
                    ..
                }) => Some((keytip, part_keytip)),
                _ => None,
            };
            vec![
                prop(
                    "prop-name",
                    before.map(panel_item_title),
                    panel_item_title(now),
                ),
                prop("prop-keytip", was.map(|w| w.0.clone()), keytip.clone()),
                prop(
                    "prop-part-keytip",
                    was.map(|w| w.1.clone()),
                    part_keytip.clone(),
                ),
            ]
        }
        _ => vec![prop(
            "prop-name",
            before.map(panel_item_title),
            panel_item_title(now),
        )],
    }
}

/// Where a change inside a panel stands: the panel's alias and the steps
/// (`rows/…`, `items/…`) from the panel down to it.
fn panel_path<'p>(parent: &'p Part, id: &'p str) -> Option<(&'p str, Vec<&'p str>)> {
    let mut steps = vec![id];
    let mut at = parent;
    loop {
        match at {
            Part::RibbonPanel(alias) => {
                steps.reverse();
                return Some((alias, steps));
            }
            Part::Child(up, step) => {
                steps.push(step);
                at = up;
            }
            _ => return None,
        }
    }
}

/// The rows a step path leads into, in one panel's rows.
fn rows_at<'r>(rows: &'r mut Vec<PanelRow>, steps: &[&str]) -> Option<&'r mut Vec<PanelRow>> {
    let [row, item, rest @ ..] = steps else {
        return Some(rows);
    };
    let index = row.strip_prefix("rows/")?.parse::<usize>().ok()?;
    let entry = item.strip_prefix("items/")?;
    let (key, n) = entry.rsplit_once('#')?;
    let n = n.parse::<usize>().ok()?;
    let found = rows
        .get_mut(index)?
        .items
        .iter_mut()
        .filter(|item| panel_item_key(item) == key)
        .nth(n)?;
    match found {
        PanelItem::SubPanel(inner) => rows_at(inner, rest),
        _ => None,
    }
}

/// Put a row or an item of a panel back as `below` has it.
fn revert_panel_child(user: &mut CuiFile, below: &CuiFile, parent: &Part, id: &str) {
    let Some((alias, steps)) = panel_path(parent, id) else {
        return;
    };
    let Some((last, path)) = steps.split_last() else {
        return;
    };
    let mut was = below
        .ribbon_panel(alias)
        .map(|p| p.rows.clone())
        .unwrap_or_default();
    let Some(panel) = user
        .ribbon_panels
        .iter_mut()
        .find(|p| p.alias.eq_ignore_ascii_case(alias))
    else {
        return;
    };
    if let Some(row) = last.strip_prefix("rows/") {
        let Some(now) = rows_at(&mut panel.rows, path) else {
            return;
        };
        // In a sub-panel that was not there before: no rows before.
        let mut none = Vec::new();
        let before = rows_at(&mut was, path).unwrap_or(&mut none);
        if let Some(index) = row.strip_prefix('-').and_then(|i| i.parse::<usize>().ok()) {
            if let Some(row) = before.get(index) {
                now.insert(index.min(now.len()), row.clone());
            }
        } else if let Ok(index) = row.parse::<usize>() {
            match before.get(index) {
                Some(row) if index < now.len() => now[index] = row.clone(),
                _ if index < now.len() => {
                    now.remove(index);
                }
                _ => {}
            }
        }
    } else if let Some(entry) = last.strip_prefix("moved/") {
        // A row put elsewhere: back after the row it followed.
        let mut none = Vec::new();
        let before = rows_at(&mut was, path).unwrap_or(&mut none).clone();
        if let Some(now) = rows_at(&mut panel.rows, path) {
            revert_entry(now, &before, entry, row_key);
        }
    } else if let Some(entry) = last.strip_prefix("items/") {
        // The row holding the item: the path up to it, then its index.
        let Some((row, up)) = path.split_last() else {
            return;
        };
        let Some(index) = row
            .strip_prefix("rows/")
            .and_then(|i| i.parse::<usize>().ok())
        else {
            return;
        };
        let before = rows_at(&mut was, up)
            .and_then(|rows| rows.get(index))
            .map(|r| r.items.clone())
            .unwrap_or_default();
        if let Some(now) = rows_at(&mut panel.rows, up).and_then(|rows| rows.get_mut(index)) {
            revert_entry(&mut now.items, &before, entry, panel_item_key);
        }
    }
}

/// Put entry `entry` (`key#n`, `-key#n` when it was taken out) of `now`
/// back as `before` has it: a removed one where it stood, a changed one as
/// it was, an added one out.
fn revert_entry<T: Clone>(now: &mut Vec<T>, before: &[T], entry: &str, key: impl Fn(&T) -> String) {
    let moved = moved_entries(before, now, &key);
    let Some((k, n)) = entry.rsplit_once('#') else {
        return;
    };
    let Ok(n) = n.parse::<usize>() else {
        return;
    };
    let nth = |list: &[T], k: &str, n: usize| {
        list.iter()
            .enumerate()
            .filter(|(_, t)| key(t) == k)
            .nth(n)
            .map(|(i, _)| i)
    };
    // Where entry `j` of `before` goes back: after the nearest entry before
    // it that is still there.
    let place = |now: &[T], j: usize| {
        (0..j)
            .rev()
            .find_map(|b| {
                let k = key(&before[b]);
                let occurrence = before[..b].iter().filter(|t| key(t) == k).count();
                nth(now, &k, occurrence).map(|p| p + 1)
            })
            .unwrap_or(0)
    };
    if let Some(k) = k.strip_prefix('-') {
        let Some(j) = nth(before, k, n) else {
            return;
        };
        let at = place(now, j);
        now.insert(at, before[j].clone());
    } else if let Some(i) = nth(now, k, n) {
        match nth(before, k, n) {
            // A moved one goes back after the entry it followed.
            Some(j) if moved[i] => {
                now.remove(i);
                let at = place(now, j);
                now.insert(at, before[j].clone());
            }
            Some(j) => now[i] = before[j].clone(),
            None => {
                now.remove(i);
            }
        }
    }
}

fn toolbar_item_key(item: &super::ToolbarItem) -> String {
    use super::ToolbarItem as I;
    match item {
        I::Tool(tool) => format!("tool:{}", tool_key(tool)),
        I::Flyout(flyout) => format!("flyout:{}", flyout.target.to_lowercase()),
        I::Separator => "separator".to_string(),
        I::Control(kind, _) => format!("control:{kind:?}").to_lowercase(),
        I::Kept(text) => format!("kept:{text}"),
    }
}

fn toolbar_item_title(item: &super::ToolbarItem) -> String {
    use super::ToolbarItem as I;
    match item {
        I::Tool(tool) => crate::ui::toolbars::button::title(&tool.title),
        I::Flyout(flyout) => flyout.target.clone(),
        I::Separator => "———".to_string(),
        I::Control(kind, _) => format!("{kind:?}"),
        I::Kept(text) => kept_name(text),
    }
}

fn toolbar_item_props(before: Option<&super::ToolbarItem>, now: &super::ToolbarItem) -> Vec<Prop> {
    use super::ToolbarItem as I;
    let tool = |item: &super::ToolbarItem| match item {
        I::Tool(tool) => Some(tool.clone()),
        _ => None,
    };
    let flyout = |item: &super::ToolbarItem| match item {
        I::Flyout(f) => Some(f.clone()),
        _ => None,
    };
    if let Some(n) = flyout(now) {
        let b = before.and_then(flyout);
        let one = |name: &'static str, value: &dyn Fn(&super::Flyout) -> String| {
            prop(name, b.as_ref().map(value), value(&n))
        };
        return vec![
            one("prop-title", &|f| f.title.clone()),
            one("prop-target", &|f| f.target.clone()),
            one("prop-image", &|f| image(&f.own_icon)),
            one("prop-tool-id", &|f| f.id.clone()),
        ];
    }
    match tool(now) {
        Some(n) => tool_props(before.and_then(tool).as_ref(), &n),
        None => vec![prop(
            "prop-name",
            before.map(toolbar_item_title),
            toolbar_item_title(now),
        )],
    }
}

fn menu_item_key(item: &super::MenuItem) -> String {
    use super::MenuItem as I;
    match item {
        I::Item(tool) => format!("item:{}", tool_key(tool)),
        I::Sub(menu) => format!("sub:{}", menu.alias.to_lowercase()),
        I::Separator => "separator".to_string(),
        I::Kept(text) => format!("kept:{text}"),
    }
}

fn menu_item_title(item: &super::MenuItem) -> String {
    use super::MenuItem as I;
    let plain = |t: &str| super::command::plain_name(t).replace('&', "");
    match item {
        I::Item(tool) => plain(&tool.title),
        I::Sub(menu) => plain(&menu.title),
        I::Separator => "———".to_string(),
        I::Kept(text) => kept_name(text),
    }
}

fn menu_item_props(before: Option<&super::MenuItem>, now: &super::MenuItem) -> Vec<Prop> {
    use super::MenuItem as I;
    match (before, now) {
        (b, I::Item(n)) => {
            let b = match b {
                Some(I::Item(b)) => Some(b),
                _ => None,
            };
            tool_props(b, n)
        }
        (b, I::Sub(n)) => {
            let b = match b {
                Some(I::Sub(b)) => Some(b),
                _ => None,
            };
            vec![
                prop("prop-title", b.map(|b| b.title.clone()), n.title.clone()),
                prop(
                    "manage-entries",
                    b.map(|b| b.items.len().to_string()),
                    n.items.len().to_string(),
                ),
            ]
        }
        (b, n) => vec![prop(
            "prop-name",
            b.map(menu_item_title),
            menu_item_title(n),
        )],
    }
}

/// A button's or item's key among its siblings: its command, else its
/// title.
fn tool_key(tool: &super::Tool) -> String {
    let key = if tool.cmd.trim().is_empty() {
        &tool.title
    } else {
        &tool.cmd
    };
    key.trim().to_lowercase()
}

fn tool_props(before: Option<&super::Tool>, now: &super::Tool) -> Vec<Prop> {
    let one = |name: &'static str, value: &dyn Fn(&super::Tool) -> String| {
        prop(name, before.map(value), value(now))
    };
    vec![
        one("prop-title", &|t| t.title.clone()),
        one("prop-label", &|t| t.label.clone()),
        one("prop-command", &|t| t.command.clone()),
        one("prop-help", &|t| t.help.clone()),
        one("prop-image-small", &|t| image(&t.small)),
        one("prop-image-large", &|t| image(&t.large)),
        one("prop-command-id", &|t| t.cmd.clone()),
        one("prop-tool-id", &|t| t.id.clone()),
    ]
}

/// The element name of a kept piece of the file.
fn kept_name(text: &str) -> String {
    let name: String = text
        .trim_start()
        .trim_start_matches('<')
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    format!("‹{name}›")
}

fn yes_no(on: bool) -> String {
    if on {
        crate::tr!("cui", "ws-yes")
    } else {
        crate::tr!("cui", "ws-no")
    }
}

/// A picture as the file keeps it; empty for none.
fn image(image: &Option<super::Image>) -> String {
    image
        .as_ref()
        .map(super::Image::to_attr)
        .unwrap_or_default()
}

/// A property's shown name.
pub fn prop_label(name: &str) -> String {
    match name {
        "prop-name" => crate::tr!("cui", "prop-name"),
        "prop-command-name" => crate::tr!("cui", "prop-command-name"),
        "prop-title" => crate::tr!("cui", "prop-title"),
        "prop-position" => crate::tr!("cui", "prop-position"),
        "prop-display" => crate::tr!("cui", "prop-display"),
        "prop-rows" => crate::tr!("cui", "prop-rows"),
        "prop-x" => crate::tr!("cui", "prop-x"),
        "prop-y" => crate::tr!("cui", "prop-y"),
        "prop-command" => crate::tr!("cui", "prop-command"),
        "prop-help" => crate::tr!("cui", "prop-help"),
        "ws-toolbars" => crate::tr!("cui", "ws-toolbars"),
        "ws-state" => crate::tr!("cui", "ws-state"),
        "ws-order" => crate::tr!("cui", "ws-order"),
        "prop-alias" => crate::tr!("cui", "prop-alias"),
        "prop-aliases" => crate::tr!("cui", "prop-aliases"),
        "prop-element-id" => crate::tr!("cui", "prop-element-id"),
        "prop-tool-id" => crate::tr!("cui", "prop-tool-id"),
        "prop-command-id" => crate::tr!("cui", "prop-command-id"),
        "prop-label" => crate::tr!("cui", "prop-label"),
        "node-keyboard" => crate::tr!("ribbon-customize", "shortcuts"),
        "prop-image-small" => crate::tr!("cui", "prop-image-small"),
        "prop-image-large" => crate::tr!("cui", "prop-image-large"),
        "prop-cli" => crate::tr!("cui", "prop-cli"),
        "prop-toolbox" => crate::tr!("cui", "prop-toolbox"),
        "prop-target" => crate::tr!("cui", "prop-target"),
        "prop-image" => crate::tr!("cui", "prop-image"),
        "prop-keytip" => crate::tr!("cui", "keytip"),
        "prop-launcher" => crate::tr!("cui", "launcher-command"),
        "prop-place" => crate::tr!("cui", "prop-place"),
        "prop-launcher-keytip" => crate::tr!("cui", "launcher-keytip"),
        "prop-part-keytip" => crate::tr!("cui", "part-keytip"),
        "prop-slideout" => crate::tr!("cui", "slideout"),
        "prop-style" => crate::tr!("cui", "button-style"),
        "prop-behavior" => crate::tr!("cui", "split-behavior"),
        "prop-panels" => crate::tr!("cui", "node-ribbon-panels"),
        "prop-tabs" => crate::tr!("cui", "node-ribbon-tabs"),
        "ws-prop-name" => crate::tr!("cui", "ws-prop-name"),
        "ws-prop-description" => crate::tr!("cui", "ws-prop-description"),
        "ws-prop-id" => crate::tr!("cui", "ws-prop-id"),
        "ws-prop-menubar" => crate::tr!("cui", "ws-prop-menubar"),
        "ws-prop-ribbon" => crate::tr!("cui", "ws-prop-ribbon"),
        "ws-prop-default" => crate::tr!("cui", "ws-prop-default"),
        "ws-prop-qat" => crate::tr!("cui", "ws-prop-qat"),
        "ws-prop-display" => crate::tr!("cui", "ws-prop-display"),
        "ws-size" => crate::tr!("toolbar", "menu-size"),
        "ws-on-switch" => crate::tr!("cui", "ws-on-switch"),
        _ if name.starts_with("attr:") => name["attr:".len()..].to_string(),
        "ws-in-list" => crate::tr!("cui", "ws-in-list"),
        _ => crate::tr!("cui", "manage-entries"),
    }
}

pub(super) fn kind_of(was_there: bool) -> Kind {
    if was_there {
        Kind::Modified
    } else {
        Kind::Added
    }
}

pub(super) fn prop(name: &'static str, before: Option<String>, now: String) -> Prop {
    Prop {
        name: name.into(),
        before,
        now,
    }
}

/// The toolbar is as before but for where it starts out.
fn only_moved(before: &Toolbar, now: &Toolbar) -> bool {
    let placed = |t: &Toolbar| Toolbar {
        pos: Default::default(),
        rows: 1,
        x: 0.0,
        y: 0.0,
        ..t.clone()
    };
    placed(before) == placed(now)
}

fn toolbar_props(before: Option<&Toolbar>, now: &Toolbar) -> Vec<Prop> {
    let pos = |t: &Toolbar| t.pos.key().to_string();
    vec![
        prop(
            "prop-title",
            before.map(|t| t.title.clone()),
            now.title.clone(),
        ),
        prop("prop-position", before.map(pos), pos(now)),
        prop(
            "prop-display",
            before.map(|t| yes_no(t.display)),
            yes_no(now.display),
        ),
        prop(
            "prop-rows",
            before.map(|t| t.rows.to_string()),
            now.rows.to_string(),
        ),
        prop("prop-x", before.map(|t| t.x.to_string()), now.x.to_string()),
        prop("prop-y", before.map(|t| t.y.to_string()), now.y.to_string()),
        prop(
            "manage-entries",
            before.map(|t| t.items.len().to_string()),
            now.items.len().to_string(),
        ),
        prop(
            "prop-element-id",
            before.map(|t| t.uid.clone()),
            now.uid.clone(),
        ),
        prop(
            "prop-alias",
            before.map(|t| t.alias.clone()),
            now.alias.clone(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::cui::{main_cui, CuiFile, Toolbar};

    fn shipped_toolbar() -> Toolbar {
        main_cui()
            .toolbars
            .first()
            .cloned()
            .expect("a shipped toolbar")
    }

    /// A toolbar of the user's is added; a shipped one changed is modified,
    /// only moved when just its place changed; reverting takes it out.
    #[test]
    fn the_user_changes_are_listed_and_go_back_one_by_one() {
        let mut moved = shipped_toolbar();
        moved.x += 40.0;
        let mut renamed = main_cui().toolbars[1].clone();
        renamed.title = "Renamed".into();
        let own = Toolbar {
            alias: "MyOwn".into(),
            title: "My own".into(),
            ..Toolbar::default()
        };
        let user = CuiFile {
            toolbars: vec![moved.clone(), renamed.clone(), own],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user.clone());
        let list = changes(&cui);
        let find = |alias: &str| {
            list.iter()
                .find(|c| c.part == Part::Toolbar(alias.into()))
                .unwrap_or_else(|| panic!("{alias} listed"))
        };
        assert_eq!(find("MyOwn").kind, Kind::Added);
        assert_eq!(find(&renamed.alias).kind, Kind::Modified);
        assert!(!find(&renamed.alias).positional);
        assert!(find(&moved.alias).positional);
        assert!(find(&renamed.alias)
            .props
            .iter()
            .any(|p| p.name == "prop-title" && p.changed()));

        let mut back = user;
        revert(&mut back, main_cui(), &Part::Toolbar("MyOwn".into()));
        revert(&mut back, main_cui(), &Part::Toolbar(renamed.alias.clone()));
        let cui = Cui::new(main_cui().clone(), Vec::new(), back);
        let list = changes(&cui);
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].part, Part::Toolbar(moved.alias));
        // Was `the_shipped_file_alone_lists_nothing`.
        {
            assert!(changes(&Cui::shipped()).is_empty());
        }
    }

    /// A panel's changed rows list under it, their items under them, a
    /// sub-panel's rows under the sub-panel; each goes back on its own.
    #[test]
    fn a_panels_rows_and_items_are_listed_and_go_back_one_by_one() {
        use crate::ui::cui::ribbon::{ButtonStyle, PanelItem, PanelRow};
        use crate::ui::cui::Tool;
        let shipped = main_cui()
            .ribbon_panels
            .iter()
            .find(|p| {
                p.rows.first().is_some_and(|r| {
                    let sub = |i: &&PanelItem| matches!(i, PanelItem::SubPanel(_));
                    r.items.len() > 1 && r.items.iter().filter(sub).count() == 1
                })
            })
            .cloned()
            .expect("a shipped panel with a sub-panel");
        let sub_at = shipped.rows[0]
            .items
            .iter()
            .position(|i| matches!(i, PanelItem::SubPanel(_)))
            .expect("sub-panel");
        let mut panel = shipped.clone();
        let new_button = PanelItem::Button {
            tool: Tool {
                title: "Mine".into(),
                command: "^C^C_LINE".into(),
                ..Tool::default()
            },
            style: ButtonStyle::SmallWithText,
        };
        // In the sub-panel's first row: a button of mine at the end.
        if let PanelItem::SubPanel(rows) = &mut panel.rows[0].items[sub_at] {
            rows[0].items.push(new_button.clone());
        }
        // The row's first item out (not the sub-panel), and a row added.
        let first = if sub_at == 0 { 1 } else { 0 };
        let taken = panel.rows[0].items.remove(first);
        panel.rows.push(PanelRow {
            items: vec![new_button.clone()],
            title: String::new(),
        });
        let user = CuiFile {
            ribbon_panels: vec![panel.clone()],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user);
        let list = changes(&cui);
        let change = list
            .iter()
            .find(|c| c.part == Part::RibbonPanel(shipped.alias.clone()))
            .expect("the panel listed");
        assert_eq!(change.children.len(), 2, "{:?}", change.children);
        let row0 = &change.children[0];
        assert_eq!(row0.kind, Kind::Modified);
        let removed = row0
            .children
            .iter()
            .find(|c| c.kind == Kind::Removed)
            .expect("the item taken out");
        assert_eq!(removed.title, panel_item_title(&taken));
        let sub = row0
            .children
            .iter()
            .find(|c| c.kind == Kind::Modified)
            .expect("the sub-panel changed");
        let added = &sub.children[0].children[0];
        assert_eq!((added.kind, added.title.as_str()), (Kind::Added, "Mine"));
        assert_eq!(change.children[1].kind, Kind::Added);

        // Back: the item taken out, the added row, the sub-panel's button.
        // As Manage does: in the file as loaded, ids filled in.
        let mut back = cui.user().clone();
        for part in [&removed.part, &change.children[1].part, &added.part] {
            revert(&mut back, main_cui(), part);
        }
        assert_eq!(back.ribbon_panels[0], shipped);
    }

    /// Many changes of one panel go back together, as Manage's OK does:
    /// rows past the tenth, and rows in a sub-panel of an added row.
    #[test]
    fn a_panels_changes_go_back_together_in_any_number() {
        use crate::ui::cui::ribbon::{ButtonStyle, PanelItem, PanelRow};
        use crate::ui::cui::Tool;
        let shipped = main_cui()
            .ribbon_panels
            .first()
            .cloned()
            .expect("a shipped panel");
        let button = |title: &str| PanelItem::Button {
            tool: Tool {
                title: title.into(),
                command: format!("^C^C_{title}"),
                ..Tool::default()
            },
            style: ButtonStyle::SmallWithText,
        };
        let row = |items: Vec<PanelItem>| PanelRow {
            items,
            title: String::new(),
        };
        let mut panel = shipped.clone();
        for n in 0..12 {
            panel.rows.push(row(vec![button(&format!("B{n}"))]));
        }
        panel.rows.push(row(vec![PanelItem::sub(vec![
            row(vec![button("S1")]),
            row(vec![button("S2")]),
        ])]));
        let user = CuiFile {
            ribbon_panels: vec![panel],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user);
        let list = changes(&cui);
        let change = list
            .iter()
            .find(|c| c.part == Part::RibbonPanel(shipped.alias.clone()))
            .expect("the panel listed");
        fn all<'c>(change: &'c Change, out: &mut Vec<&'c Part>) {
            for child in &change.children {
                out.push(&child.part);
                all(child, out);
            }
        }
        let mut parts = Vec::new();
        all(change, &mut parts);
        assert!(parts.len() > 13, "{parts:?}");
        // In the order they were listed (the set Manage keeps sorts them
        // as text): put in order, each still finds its row.
        parts.sort_by_key(|part| format!("{part:?}"));
        revert_order(&mut parts);
        let mut back = cui.user().clone();
        for part in parts {
            revert(&mut back, main_cui(), part);
        }
        assert_eq!(back.ribbon_panels[0], shipped);
    }

    /// A menu with an item taken out and one added lists both inside it,
    /// in place; each goes back on its own.
    #[test]
    fn a_menus_items_are_listed_and_go_back_one_by_one() {
        use crate::ui::cui::{MenuItem, Tool};
        let shipped = main_cui()
            .menus
            .iter()
            .find(|m| {
                m.items
                    .iter()
                    .filter(|i| matches!(i, MenuItem::Item(_)))
                    .count()
                    > 2
            })
            .cloned()
            .expect("a shipped menu");
        let mut menu = shipped.clone();
        let gone = menu.items.remove(1);
        menu.items.push(MenuItem::Item(Tool {
            title: "Mine".into(),
            cmd: "mine".into(),
            ..Tool::default()
        }));
        let user = CuiFile {
            menus: vec![menu],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user.clone());
        let list = changes(&cui);
        let change = list
            .iter()
            .find(|c| c.part == Part::Menu(shipped.alias.clone()))
            .expect("the menu listed");
        let kinds: Vec<Kind> = change.children.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [Kind::Removed, Kind::Added], "{:?}", change.children);
        assert_eq!(change.children[0].title, menu_item_title(&gone));

        // The removed item back: where it was; the added one stays.
        let mut back = user.clone();
        revert(&mut back, main_cui(), &change.children[0].part);
        assert_eq!(back.menus[0].items[1], gone);
        assert_eq!(back.menus[0].items.len(), shipped.items.len() + 1);
        // The added one out too: the menu as shipped.
        revert(&mut back, main_cui(), &change.children[1].part);
        assert_eq!(back.menus[0].items, shipped.items);
    }

    /// One item dragged to the end of a toolbar: only that item shows, as a
    /// positional change, and so does the toolbar; it goes back in place.
    #[test]
    fn a_moved_item_alone_shows_as_positional_and_goes_back() {
        let shipped = main_cui()
            .toolbars
            .iter()
            .find(|t| t.items.len() > 3)
            .cloned()
            .expect("a shipped toolbar");
        let mut toolbar = shipped.clone();
        let item = toolbar.items.remove(0);
        toolbar.items.push(item);
        let user = CuiFile {
            toolbars: vec![toolbar],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user.clone());
        let list = changes(&cui);
        let change = list
            .iter()
            .find(|c| c.part == Part::Toolbar(shipped.alias.clone()))
            .expect("the toolbar listed");
        assert!(change.positional);
        assert_eq!(change.children.len(), 1, "{:?}", change.children);
        assert!(change.children[0].positional);
        assert_eq!(
            change.children[0].title,
            toolbar_item_title(&shipped.items[0])
        );
        let mut back = user.clone();
        revert(&mut back, main_cui(), &change.children[0].part);
        assert_eq!(back.toolbars[0].items, shipped.items);
    }

    /// A workspace's toolbar docked elsewhere and a panel's rows put in
    /// another order are positional changes; a moved row goes back.
    #[test]
    fn placed_toolbars_and_moved_rows_are_positional() {
        let mut workspace = main_cui()
            .workspaces
            .iter()
            .find(|w| !w.toolbars.is_empty())
            .cloned()
            .expect("a workspace with toolbars");
        workspace.toolbars[0].row += 1;
        // Two rows side by side in the slide-out (or both always shown).
        let (panel, at) = main_cui()
            .ribbon_panels
            .iter()
            .find_map(|p| {
                let from = p.slideout_from.unwrap_or(p.rows.len());
                (0..p.rows.len().saturating_sub(1))
                    .find(|&i| (i + 1 < from || i >= from) && p.rows[i] != p.rows[i + 1])
                    .map(|i| (p.clone(), i))
            })
            .expect("a panel with two rows");
        let mut moved = panel.clone();
        moved.rows.swap(at, at + 1);
        let tab = main_cui()
            .ribbon_tabs
            .iter()
            .find(|t| t.panels.len() > 2)
            .cloned()
            .expect("a tab with panels");
        let mut panels_moved = tab.clone();
        panels_moved.panels.swap(0, 1);
        let user = CuiFile {
            workspaces: vec![workspace.clone()],
            ribbon_panels: vec![moved],
            ribbon_tabs: vec![panels_moved],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user.clone());
        let list = changes(&cui);
        let ws = list
            .iter()
            .find(|c| c.part == Part::Workspace(workspace.name.clone()))
            .expect("the workspace listed");
        assert!(ws.positional, "{:?}", ws.children);
        let tab_change = list
            .iter()
            .find(|c| c.part == Part::RibbonTab(tab.alias.clone()))
            .expect("the tab listed");
        assert!(tab_change.positional, "{:?}", tab_change.props);
        let change = list
            .iter()
            .find(|c| c.part == Part::RibbonPanel(panel.alias.clone()))
            .expect("the panel listed");
        assert!(change.positional);
        assert_eq!(change.children.len(), 1, "{:?}", change.children);
        let mut back = user.clone();
        revert(&mut back, main_cui(), &change.children[0].part);
        assert_eq!(back.ribbon_panels[0].rows, panel.rows);
    }

    /// A workspace's toolbar taken out shows as removed under its list's
    /// heading, and goes back.
    #[test]
    fn a_workspaces_toolbar_taken_out_shows_and_goes_back() {
        let shipped = main_cui()
            .workspaces
            .iter()
            .find(|w| w.toolbars.len() > 1)
            .cloned()
            .expect("a workspace with toolbars");
        let mut workspace = shipped.clone();
        let gone = workspace.toolbars.remove(0);
        let user = CuiFile {
            workspaces: vec![workspace],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user.clone());
        let list = changes(&cui);
        let change = list
            .iter()
            .find(|c| c.part == Part::Workspace(shipped.name.clone()))
            .expect("the workspace listed");
        let removed: Vec<&Change> = change
            .children
            .iter()
            .filter(|c| c.kind == Kind::Removed)
            .collect();
        assert_eq!(removed.len(), 1, "{:?}", change.children);
        assert_eq!(removed[0].heading, Some("ws-toolbars"));
        let mut back = user;
        revert(&mut back, main_cui(), &removed[0].part);
        assert_eq!(back.workspaces[0].toolbars[0], gone);
        assert_eq!(back.workspaces[0].toolbars, shipped.toolbars);
    }

    /// A shipped menu deleted shows as removed, as it was, and comes back.
    #[test]
    fn a_deleted_menu_shows_as_removed_and_comes_back() {
        let shipped = main_cui().menus[0].clone();
        let user = CuiFile {
            menus: vec![crate::ui::cui::Menu {
                alias: shipped.alias.clone(),
                title: shipped.title.clone(),
                deleted: true,
                ..Default::default()
            }],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user.clone());
        assert!(cui.resolved().menu(&shipped.alias).is_none());
        let list = changes(&cui);
        let change = list
            .iter()
            .find(|c| c.part == Part::Menu(shipped.alias.clone()))
            .expect("listed");
        assert_eq!(change.kind, Kind::Removed);
        assert!(change.children.is_empty(), "no items of its own");
        let mut back = user;
        revert(&mut back, main_cui(), &change.part);
        assert!(back.menus.is_empty());
    }

    /// A shipped workspace taken out of the list shows as removed, and
    /// goes back where it was.
    #[test]
    fn a_deleted_workspace_shows_as_removed_and_comes_back() {
        let list = main_cui().switch_list();
        let at = list
            .iter()
            .position(|e| !e.is_separator())
            .expect("a workspace");
        let mut mine = list.clone();
        let gone = mine.remove(at);
        let user = CuiFile {
            workspace_list: Some(mine),
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user.clone());
        let changes = changes(&cui);
        let removed: Vec<&Change> = changes.iter().filter(|c| c.kind == Kind::Removed).collect();
        assert_eq!(removed.len(), 1, "{changes:?}");
        assert_eq!(removed[0].part.category(), Category::Workspaces);
        let mut back = user;
        revert(&mut back, main_cui(), &removed[0].part);
        // The files' own list again: the user's goes, and the workspace is
        // back where it was.
        assert!(back.workspace_list.is_none(), "{:?}", back.workspace_list);
        let merged = Cui::new(main_cui().clone(), Vec::new(), back)
            .resolved()
            .switch_list();
        assert_eq!(merged[at], gone);
        assert_eq!(merged, list);
    }
}
