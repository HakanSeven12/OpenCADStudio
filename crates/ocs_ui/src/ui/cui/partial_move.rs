//! Elements moved or copied into a loaded partial file, with what they use.
//!
//! One of the user's own moves: its own commands go along, and the own
//! toolbars its flyouts open or the own panels on it. What is used
//! elsewhere too is copied. What refers to a moved element follows. Any
//! other element is copied, and stays where it is. OCS's own things stay
//! referred to: every OCS has them.

use std::collections::HashMap;

use super::command;
use super::edit::{self, EditError};
use super::edit_toolbox::Files;
use super::merge::{group_alias, unprefixed};
use super::partial::{copy_own_commands, own_menus, owner, plain_id, refers_wrongly, same};
use super::rename::{menu_ids, renamed, Renames};
use super::ribbon::MY_TOOLS;
use super::workspace::new_workspace_id;
use super::{CuiFile, Menu, ToolbarItem, Workspace, WsListEntry, WsRef};

/// The kinds of element known by an alias with the group in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Toolbar,
    /// A pull-down menu, or one inside it.
    Menu,
    Tab,
    Panel,
}

/// What goes in a partial file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Toolbar(String),
    /// A pull-down menu.
    Menu(String),
    /// A right-click menu.
    ShortcutMenu(String),
    Tab(String),
    Panel(String),
    /// A command of the Command List, by its id.
    Command(String),
    /// A toolbox of the Command List with its commands.
    Toolbox(String),
    /// What a double-click on an object of that kind runs.
    DoubleClick(String),
    /// What a button of a group (`AUX2`) runs.
    MouseButton(String, usize),
    /// Workspace `name`, copied as `title`.
    Workspace {
        name: String,
        title: String,
    },
}

/// What [`take`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// The element's name in effect in its new file.
    pub alias: String,
    /// The toolbars that moved, by their alias before and after: what shows
    /// them is to follow.
    pub toolbars: Vec<(String, String)>,
    /// The titles of what went along with the element.
    pub along: Vec<String>,
}

/// An element, by its kind and its alias in effect.
type Element = (Kind, String);

/// An element's name before and after.
type Named = (Kind, String, String);

/// Whether `file` has the element.
fn has(file: &CuiFile, kind: Kind, alias: &str) -> bool {
    match kind {
        Kind::Toolbar => file.toolbar(alias).is_some(),
        Kind::Menu => file.menus.iter().any(|menu| edit::has_menu(menu, alias)),
        Kind::Tab => file.ribbon_tab(alias).is_some(),
        Kind::Panel => file.ribbon_panel(alias).is_some(),
    }
}

/// The toolbars the flyouts of `items` open.
fn flyouts(items: &[ToolbarItem]) -> impl Iterator<Item = Element> + '_ {
    items.iter().filter_map(|item| match item {
        ToolbarItem::Flyout(flyout) => Some((Kind::Toolbar, flyout.target.clone())),
        _ => None,
    })
}

/// The elements that element of `file` refers to.
fn uses(file: &CuiFile, (kind, alias): &Element) -> Vec<Element> {
    match kind {
        Kind::Toolbar => file
            .toolbar(alias)
            .map(|t| flyouts(&t.items).collect())
            .unwrap_or_default(),
        Kind::Tab => file
            .ribbon_tab(alias)
            .map(|t| t.panels.iter().map(|p| (Kind::Panel, p.clone())).collect())
            .unwrap_or_default(),
        Kind::Menu | Kind::Panel => Vec::new(),
    }
}

/// The elements a workspace shows.
fn shown_in(workspace: &Workspace) -> Vec<Element> {
    let toolbars = workspace.toolbars.iter().map(|t| t.alias.clone());
    let menus = workspace.menus.iter().flatten().map(|m| m.id.clone());
    let tabs = workspace.ribbon_tabs.iter().flatten().map(|t| t.id.clone());
    toolbars
        .map(|alias| (Kind::Toolbar, alias))
        .chain(menus.map(|alias| (Kind::Menu, alias)))
        .chain(tabs.map(|alias| (Kind::Tab, alias)))
        .collect()
}

fn is_in(set: &[Element], (kind, alias): &Element) -> bool {
    set.iter().any(|(k, a)| k == kind && same(a, alias))
}

/// The new names by the old ones, for [`renamed`].
fn renames<'a>(names: impl IntoIterator<Item = &'a Named>) -> Renames {
    let mut to = Renames::default();
    for (kind, old, new) in names {
        let map = match kind {
            Kind::Toolbar => &mut to.toolbars,
            Kind::Menu => &mut to.menus,
            Kind::Tab => &mut to.ribbon_tabs,
            Kind::Panel => &mut to.ribbon_panels,
        };
        map.insert(old.to_ascii_lowercase(), new.clone());
    }
    to
}

/// The ribbon tabs a workspace that lists none shows: all but those of the
/// partial files.
fn all_tabs(resolved: &CuiFile, partials: &[CuiFile]) -> Vec<WsRef> {
    let mut out: Vec<WsRef> = Vec::new();
    let tabs = resolved.ribbon_tabs.iter().map(|t| &t.alias);
    for id in resolved.shipped_tabs.iter().chain(tabs) {
        if owner(partials, id).is_none()
            && !crate::ui::ribbon::native::is_workspace_tab(id)
            && !out.iter().any(|t| same(&t.id, id))
        {
            out.push(WsRef::new(id.clone()));
        }
    }
    out
}

/// The workspaces of OCS and the user's own that show one of `moved` (menus
/// and tabs) without naming it get their lists written out: a partial
/// file's are shown only where they are listed.
fn list_out(
    user: &mut CuiFile,
    resolved: &CuiFile,
    partials: &[CuiFile],
    moved: &[Element],
) -> Result<(), EditError> {
    let theirs = |workspace: &Workspace| {
        partials
            .iter()
            .flat_map(|p| &p.workspaces)
            .any(|w| same(w.uid(), workspace.uid()))
    };
    let names = |list: &Option<Vec<WsRef>>, id: &str| {
        list.iter().flatten().any(|entry| same(&entry.id, id))
    };
    for workspace in resolved.workspaces.iter().filter(|w| !theirs(w)) {
        let own = user.workspace(&workspace.name);
        let needed = moved.iter().any(|(kind, alias)| match kind {
            Kind::Menu => {
                let shows = workspace.menus.is_none() || names(&workspace.menus, alias);
                shows && !own.is_some_and(|w| names(&w.menus, alias))
            }
            Kind::Tab => {
                let shows = workspace.lists_ribbon_tab(alias);
                shows && !own.is_some_and(|w| names(&w.ribbon_tabs, alias))
            }
            Kind::Toolbar | Kind::Panel => false,
        });
        if !needed {
            continue;
        }
        let of = |kind: Kind| moved.iter().any(|(k, _)| *k == kind);
        edit::edit_workspace(user, resolved, &workspace.name, |w| {
            if of(Kind::Menu) && w.menus.is_none() {
                w.menus = Some(own_menus(resolved, partials));
            }
            if of(Kind::Tab) && w.ribbon_tabs.is_none() {
                w.ribbon_tabs = Some(all_tabs(resolved, partials));
            }
        })?;
    }
    Ok(())
}

/// Workspace `name` as its copy `title`: everything it shows written out,
/// so it looks the same on another computer.
fn workspace_copy(
    resolved: &CuiFile,
    partials: &[CuiFile],
    name: &str,
    title: &str,
) -> Result<Workspace, EditError> {
    let title = title.trim();
    let from = resolved.workspace(name).ok_or(EditError::Missing)?;
    if !edit::valid_title(title) {
        return Err(EditError::BadTitle);
    }
    if resolved.workspace(title).is_some() {
        return Err(EditError::NameTaken);
    }
    let id = new_workspace_id(title, |id| {
        resolved.workspaces.iter().any(|w| same(w.uid(), id))
    });
    let mut copy = Workspace {
        name: title.to_string(),
        id,
        default: false,
        // Exactly these: a menu or tab the other computer has more of is
        // not added.
        known_menus: Vec::new(),
        known_tabs: Vec::new(),
        follows_tabs: false,
        ..from.clone()
    };
    if copy.menus.is_none() {
        copy.menus = Some(own_menus(resolved, partials));
    }
    // Before OCS told its own tabs a list of them would leave those out.
    if copy.ribbon_tabs.is_none() && !resolved.shipped_tabs.is_empty() {
        copy.ribbon_tabs = Some(all_tabs(resolved, partials));
    }
    Ok(copy)
}

/// The top menus, toolbars, tabs and panels of `set` as they are in effect.
fn elements(resolved: &CuiFile, set: &[Element]) -> CuiFile {
    let mut one = CuiFile::default();
    for (kind, alias) in set {
        match kind {
            Kind::Toolbar => one.toolbars.extend(resolved.toolbar(alias).cloned()),
            Kind::Menu => one.menus.extend(resolved.menu(alias).cloned()),
            Kind::Tab => one.ribbon_tabs.extend(resolved.ribbon_tab(alias).cloned()),
            Kind::Panel => one
                .ribbon_panels
                .extend(resolved.ribbon_panel(alias).cloned()),
        }
    }
    one
}

/// The titles of what `one` holds, but for its first element of the kind
/// that was asked for.
fn titles(one: &CuiFile, root: Option<&Element>) -> Vec<String> {
    let is_root = |kind: Kind, alias: &str| root.is_some_and(|(k, a)| *k == kind && same(a, alias));
    let mut out = Vec::new();
    let mut add = |kind: Kind, alias: &str, title: &str| {
        if !is_root(kind, alias) {
            out.push(crate::ui::toolbars::button::title(title));
        }
    };
    for t in &one.toolbars {
        add(Kind::Toolbar, &t.alias, &t.title);
    }
    for m in &one.menus {
        add(Kind::Menu, &m.alias, &m.title.replace('&', ""));
    }
    for t in &one.ribbon_tabs {
        add(Kind::Tab, &t.alias, t.tree_title());
    }
    for p in &one.ribbon_panels {
        add(Kind::Panel, &p.alias, p.tree_title());
    }
    out
}

/// Put a double-click action or mouse button in the partial file of
/// `group`, in place of the one it has. The user's own action for a kind
/// OCS has none for moves; any other is copied.
fn take_mouse(
    mut files: Files<'_>,
    main: &CuiFile,
    resolved: &CuiFile,
    what: &What,
    group: &str,
) -> Result<Taken, EditError> {
    use super::mouse;
    fn again<'b>(files: &'b mut Files<'_>) -> Files<'b> {
        Files {
            user: &mut *files.user,
            partials: &mut *files.partials,
        }
    }
    let alias = match what {
        What::DoubleClick(id) => {
            let from = owner(files.partials, id);
            let action = match from {
                Some(at) => {
                    let one = super::merge::prefixed(&files.partials[at]);
                    let kind = plain_id(id, std::iter::once(one.group.as_str()));
                    one.double_click(kind).cloned()
                }
                None => resolved.double_click(id).cloned(),
            }
            .ok_or(EditError::Missing)?;
            let alias = group_alias(group, &action.kind);
            mouse::set_double_click(again(&mut files), resolved, &alias, |new| {
                new.name = action.name.clone();
                new.command = action.command.clone();
            })?;
            if from.is_none() && main.double_click(&action.kind).is_none() {
                files
                    .user
                    .double_clicks
                    .retain(|d| !same(&d.kind, &action.kind));
            }
            alias
        }
        What::MouseButton(id, button) => {
            let slot = match owner(files.partials, id) {
                Some(at) => {
                    let one = super::merge::prefixed(&files.partials[at]);
                    let own = plain_id(id, std::iter::once(one.group.as_str()));
                    one.mouse_button(own, *button).cloned()
                }
                None => resolved.mouse_button(id, *button).cloned(),
            };
            let groups = files.partials.iter().map(|p| p.group.as_str());
            let alias = group_alias(group, plain_id(id, groups));
            let command = slot.map(|slot| slot.command).unwrap_or_default();
            mouse::set_mouse_button(files, resolved, &alias, *button, &command)?;
            alias
        }
        _ => return Err(EditError::Missing),
    };
    Ok(Taken {
        alias,
        ..Taken::default()
    })
}

/// The elements of `set`, with every menu inside a menu of it.
fn with_menus(resolved: &CuiFile, set: &[Element]) -> Vec<Element> {
    let mut out = Vec::new();
    for (kind, alias) in set {
        match resolved.menu(alias).filter(|_| *kind == Kind::Menu) {
            Some(menu) => {
                let mut ids = Vec::new();
                menu_ids(menu, &mut ids);
                out.extend(ids.into_iter().map(|(alias, _)| (Kind::Menu, alias)));
            }
            None => out.push((*kind, alias.clone())),
        }
    }
    out
}

/// The files before [`take`] changes them, and which partial file it fills.
struct Before<'a> {
    user: &'a CuiFile,
    main: &'a CuiFile,
    resolved: &'a CuiFile,
    partials: &'a [CuiFile],
    /// The partial file things go in.
    at: usize,
}

impl Before<'_> {
    /// The element `what` names. A right-click menu or a workspace is none:
    /// its copy goes in `one`.
    fn root(&self, what: &What, one: &mut CuiFile) -> Result<Option<Element>, EditError> {
        let &Before {
            resolved,
            partials,
            at,
            ..
        } = self;
        let root: Option<Element> = match what {
            What::Toolbar(alias) => Some((Kind::Toolbar, alias.clone())),
            What::Menu(alias) => Some((Kind::Menu, alias.clone())),
            What::Tab(alias) => Some((Kind::Tab, alias.clone())),
            What::Panel(alias) => Some((Kind::Panel, alias.clone())),
            What::ShortcutMenu(alias) => {
                let menu = resolved.shortcut_menu(alias).ok_or(EditError::Missing)?;
                let taken = |m: &Menu| m.answers().iter().any(|a| menu.answers_to(a));
                if partials[at].shortcut_menus.iter().any(taken) {
                    return Err(EditError::AliasTaken);
                }
                one.shortcut_menus.push(menu.clone());
                None
            }
            What::Workspace { name, title } => {
                one.workspaces
                    .push(workspace_copy(resolved, partials, name, title)?);
                None
            }
            // `take_mouse` has these.
            What::Command(_)
            | What::Toolbox(_)
            | What::DoubleClick(_)
            | What::MouseButton(..) => return Err(EditError::Missing),
        };
        if let Some((kind, alias)) = &root {
            let my_tools = *kind == Kind::Tab && same(alias, MY_TOOLS);
            if my_tools || !has(resolved, *kind, alias) || owner(partials, alias) == Some(at) {
                return Err(EditError::Missing);
            }
        }
        Ok(root)
    }

    /// Whether the element is the user's own, and in no partial file.
    fn own(&self, (kind, alias): &Element) -> bool {
        let shipped = *kind == Kind::Tab
            && (same(alias, MY_TOOLS)
                || self.resolved.shipped_tabs.iter().any(|t| same(t, alias)));
        has(self.user, *kind, alias)
            && !shipped
            && !has(self.main, *kind, alias)
            && owner(self.partials, alias).is_none()
    }

    /// What goes: the element, and the user's own (or its own file's) that
    /// it uses, and that those use. `workspaces` are the ones that go.
    fn going(&self, root: Option<&Element>, workspaces: &[Workspace]) -> Vec<Element> {
        let source = match root {
            Some((_, alias)) => owner(self.partials, alias),
            None => None,
        };
        // A workspace takes what other partial files have too: they may not be
        // loaded where it goes.
        let is_workspace = !workspaces.is_empty();
        let along = |element: &Element| {
            let from = owner(self.partials, &element.1);
            has(self.resolved, element.0, &element.1)
                && (self.own(element)
                    || (from.is_some()
                        && from != Some(self.at)
                        && (is_workspace || from == source)))
        };
        let mut set: Vec<Element> = match root {
            Some(root) => vec![root.clone()],
            None => Vec::new(),
        };
        for element in workspaces.iter().flat_map(shown_in) {
            if along(&element) && !is_in(&set, &element) {
                set.push(element);
            }
        }
        let mut next = 0;
        while next < set.len() {
            for element in uses(self.resolved, &set[next]) {
                if along(&element) && !is_in(&set, &element) {
                    set.push(element);
                }
            }
            next += 1;
        }
        set
    }

    /// Which of `set` move: not one that something which stays uses too.
    fn moving(&self, root: Option<&Element>, set: &[Element]) -> Vec<Element> {
        let resolved = self.resolved;
        let mut moving: Vec<Element> = match root {
            Some(root) if self.own(root) => set.to_vec(),
            _ => Vec::new(),
        };
        loop {
            let toolbars = resolved.toolbars.iter().map(|t| (Kind::Toolbar, &t.alias));
            let tabs = resolved.ribbon_tabs.iter().map(|t| (Kind::Tab, &t.alias));
            let qat = resolved.qat.iter().flat_map(|qat| flyouts(&qat.items));
            let kept: Vec<Element> = toolbars
                .chain(tabs)
                .map(|(kind, alias)| (kind, alias.clone()))
                .filter(|element| !is_in(&moving, element))
                .flat_map(|element| uses(resolved, &element))
                .chain(qat)
                .collect();
            let before = moving.len();
            moving.retain(|e| root == Some(e) || !is_in(&kept, e));
            if moving.len() == before {
                break;
            }
        }
        moving
    }

    /// The names of `set` in the file: as they are, unless taken.
    fn names(&self, set: &[Element]) -> Vec<Named> {
        let &Before {
            main,
            resolved,
            partials,
            at,
            ..
        } = self;
        let partial = &partials[at];
        let mut names: Vec<Named> = Vec::new();
        for (kind, old) in with_menus(resolved, set) {
            let from = owner(partials, &old).map(|at| partials[at].group.as_str());
            let new = edit::unique(plain_id(&old, from.into_iter()), |alias| {
                has(main, kind, alias)
                    || has(partial, kind, alias)
                    || has(resolved, kind, &group_alias(&partial.group, alias))
                    || names
                        .iter()
                        .any(|(k, _, new)| *k == kind && same(new, alias))
            });
            names.push((kind, old, new));
        }
        names
    }

    /// Whether the user's own right-click menu `alias` moves; the user's
    /// changes of one of OCS's stay the user's.
    fn moves_menu(&self, alias: &str) -> bool {
        self.user.shortcut_menu(alias).is_some()
            && self.main.shortcut_menu(alias).is_none()
            && !self
                .partials
                .iter()
                .enumerate()
                .any(|(index, p)| index != self.at && p.shortcut_menu(alias).is_some())
    }

    /// Whether something that stays runs command `id`; `moved_menu` is the
    /// right-click menu that moves.
    fn still_run(&self, id: &str, moving: &[Element], moved_menu: Option<&str>) -> bool {
        let place = |place: &command::Place| match &place.at {
            command::PlaceAt::Toolbar(alias, _) => (Kind::Toolbar, alias.clone()),
            command::PlaceAt::Panel(alias, ..) => (Kind::Panel, alias.clone()),
            command::PlaceAt::Menu(alias, _) => (Kind::Menu, alias.clone()),
            command::PlaceAt::Qat(_)
            | command::PlaceAt::DoubleClick(_)
            | command::PlaceAt::MouseButton(..) => (Kind::Toolbar, String::new()),
        };
        let on_switch = self.resolved.workspaces.iter().flat_map(|w| &w.on_switch);
        let is_moved_menu = |at: &Element| {
            at.0 == Kind::Menu && moved_menu.is_some_and(|alias| same(&at.1, alias))
        };
        command::uses_of(self.resolved, id)
            .iter()
            .map(place)
            .any(|at| !is_in(moving, &at) && !is_moved_menu(&at))
            || on_switch.into_iter().any(|on| same(on, id))
    }
}

/// Takes what moved out of the user's file, and makes what refers to it, in
/// that file and in the partial files but `at`, follow. `gone` are the
/// commands that moved, by their id before.
fn leave_user(
    files: Files<'_>,
    at: usize,
    moving: &[Element],
    moved: &[Named],
    gone: HashMap<String, String>,
) {
    let Files { user, partials } = files;
    let is_moved = |kind: Kind, alias: &str| is_in(moving, &(kind, alias.to_string()));
    user.toolbars.retain(|t| !is_moved(Kind::Toolbar, &t.alias));
    user.menus.retain(|m| !is_moved(Kind::Menu, &m.alias));
    user.ribbon_tabs.retain(|t| !is_moved(Kind::Tab, &t.alias));
    user.ribbon_panels
        .retain(|p| !is_moved(Kind::Panel, &p.alias));
    let is_gone = |id: &str| gone.contains_key(&id.to_ascii_lowercase());
    user.commands.retain(|c| !is_gone(&c.id));
    for toolbox in &mut user.toolboxes {
        toolbox.order.retain(|id| !is_gone(id));
    }
    if !moved.is_empty() || !gone.is_empty() {
        let to = Renames {
            commands: gone,
            ..renames(moved)
        };
        *user = renamed(user, &to);
        for (index, other) in partials.iter_mut().enumerate() {
            if index != at {
                *other = renamed(other, &to);
            }
        }
    }
}

/// `one` with ids that fit `partial`: without the groups `from` of the other
/// partial files, and none that the file has.
fn own_ids(mut one: CuiFile, partial: &CuiFile, from: &[String]) -> CuiFile {
    let plain = |id: &str| plain_id(id, from.iter().map(String::as_str)).to_string();
    for toolbar in &mut one.toolbars {
        toolbar.uid = plain(&toolbar.uid);
        for item in &mut toolbar.items {
            if let ToolbarItem::Flyout(flyout) = item {
                flyout.id = plain(&flyout.id);
            }
        }
    }
    let mut one = unprefixed(&one, partial);
    // A right-click menu copied from another partial file leaves that
    // file's group behind.
    for menu in &mut one.shortcut_menus {
        menu.alias = edit::unique(&plain(&menu.alias), |id| {
            partial.shortcut_menus.iter().any(|m| same(&m.alias, id))
        });
    }
    for toolbar in &mut one.toolbars {
        let uid = toolbar.uid.clone();
        if !uid.is_empty() && partial.toolbars.iter().any(|t| same(&t.uid, &uid)) {
            let name = toolbar.alias.strip_prefix("TB_").unwrap_or(&toolbar.alias);
            toolbar.uid = format!("tb{name}");
        }
    }
    one
}

/// Put `what` in the partial file of `group`: see the module's text.
pub fn take(
    files: Files<'_>,
    main: &CuiFile,
    resolved: &CuiFile,
    what: &What,
    group: &str,
) -> Result<Taken, EditError> {
    if matches!(what, What::DoubleClick(_) | What::MouseButton(..)) {
        return take_mouse(files, main, resolved, what, group);
    }
    if matches!(what, What::Command(_) | What::Toolbox(_)) {
        return super::partial_tools::take(files, main, resolved, what, group);
    }
    let Files { user, partials } = files;
    let at = partials
        .iter()
        .position(|p| same(&p.group, group))
        .ok_or(EditError::Missing)?;
    let group = partials[at].group.clone();
    let mut one = CuiFile::default();
    let before = Before {
        user,
        main,
        resolved,
        partials,
        at,
    };
    let root = before.root(what, &mut one)?;
    let set = before.going(root.as_ref(), &one.workspaces);
    let moving = before.moving(root.as_ref(), &set);
    let names = before.names(&set);

    // They go in under those names, with the commands they use.
    let shown = |names: &[Named]| -> Vec<Named> {
        names
            .iter()
            .map(|(kind, old, new)| (*kind, old.clone(), group_alias(&group, new)))
            .collect()
    };
    let mut from: Vec<String> = Vec::new();
    for (index, file) in partials.iter().enumerate() {
        if index != at {
            from.push(file.group.clone());
        }
    }
    let gone_along = elements(resolved, &set);
    let along_titles = titles(&gone_along, root.as_ref());
    one.toolbars = gone_along.toolbars;
    one.menus = gone_along.menus;
    one.ribbon_tabs = gone_along.ribbon_tabs;
    one.ribbon_panels = gone_along.ribbon_panels;
    let moved: Vec<Named> = names
        .iter()
        .filter(|(kind, old, _)| is_in(&with_menus(resolved, &moving), &(*kind, old.clone())))
        .cloned()
        .collect();
    if !moved.is_empty() {
        list_out(user, resolved, partials, &moving)?;
    }
    let partial = &mut partials[at];
    let commands = copy_own_commands(&mut one, main, resolved, user, partial);
    let one = renamed(&one, &renames(&shown(&names)));
    if refers_wrongly(&one, partial) {
        return Err(EditError::AliasTaken);
    }
    let one = own_ids(one, partial, &from);
    let menu_id = one
        .shortcut_menus
        .first()
        .map(|menu| group_alias(&group, &menu.alias));

    // What the file referred to of the user's is now its own.
    if !moved.is_empty() {
        *partial = renamed(partial, &renames(&moved));
    }
    let mut along = along_titles;
    along.extend(commands.iter().filter_map(|(id, _)| {
        let command = resolved.command(id)?;
        Some(crate::ui::toolbars::button::title(&command.name))
    }));
    if let Some(list) = partial.workspace_list.as_mut() {
        list.extend(
            one.workspaces
                .iter()
                .map(|w| WsListEntry::workspace(w.name.clone())),
        );
    }
    partial.toolbars.extend(one.toolbars);
    partial.menus.extend(one.menus);
    partial.ribbon_tabs.extend(one.ribbon_tabs);
    partial.ribbon_panels.extend(one.ribbon_panels);
    partial.workspaces.extend(one.workspaces);
    partial.shortcut_menus.extend(one.shortcut_menus);
    command::adopt(partial, &main.commands);

    let alias = match what {
        What::Workspace { title, .. } => title.trim().to_string(),
        What::ShortcutMenu(_) => menu_id.unwrap_or_default(),
        _ => names
            .first()
            .map(|(_, _, new)| group_alias(&group, new))
            .unwrap_or_default(),
    };
    let before = Before {
        user,
        main,
        resolved,
        partials,
        at,
    };
    let moves_menu = matches!(what, What::ShortcutMenu(alias) if before.moves_menu(alias));
    let gone: HashMap<String, String> = if moved.is_empty() && !moves_menu {
        HashMap::new()
    } else {
        // Their own commands go too, unless something else runs them.
        let moved_menu = moves_menu.then_some(alias.as_str());
        commands
            .into_iter()
            .filter(|(id, _)| {
                before.user.command(id).is_some()
                    && main.command(id).is_none()
                    && !before.still_run(id, &moving, moved_menu)
            })
            .map(|(id, new)| (id.to_ascii_lowercase(), group_alias(&group, &new)))
            .collect()
    };
    if let (true, What::ShortcutMenu(alias)) = (moves_menu, what) {
        user.shortcut_menus.retain(|m| !same(&m.alias, alias));
    }

    // What moved leaves the user's file, and what refers to it follows.
    let moved = shown(&moved);
    leave_user(Files { user, partials }, at, &moving, &moved, gone);
    Ok(Taken {
        alias,
        toolbars: moved
            .into_iter()
            .filter(|(kind, ..)| *kind == Kind::Toolbar)
            .map(|(_, old, new)| (old, new))
            .collect(),
        along,
    })
}

#[cfg(test)]
#[path = "partial_move_tests.rs"]
mod tests;
