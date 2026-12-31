//! Edits of the customization in the Customize window. Each works on the
//! user's file: a shipped (or partial) toolbar edited is copied there
//! whole and changed there, as an override; "Revert to default" drops the
//! override again.

use super::{ControlKind, CuiFile, Flyout, Tool, Toolbar, ToolbarItem, ToolbarPos};

/// Why an edit was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// The title is empty or holds a character other than a letter, a
    /// digit, `-`, `_` or a space.
    BadTitle,
    /// Another toolbar already has that alias.
    AliasTaken,
    /// No such toolbar or item.
    Missing,
    /// Only a toolbar of the user's own can be deleted; a shipped one is
    /// reverted or hidden.
    Shipped,
    /// Another workspace already has that name.
    NameTaken,
    /// The last workspace cannot be removed.
    LastWorkspace,
    /// A toolbox that still holds tools cannot be deleted.
    NotEmpty,
    /// A tool still used cannot be deleted: the places that use it.
    InUse(Vec<String>),
}

/// Whether `title` may name a toolbar: letters, digits, `-`, `_`, spaces.
pub fn valid_title(title: &str) -> bool {
    let title = title.trim();
    !title.is_empty()
        && title
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
}

/// An alias made from a title: lower case, words joined by `-`.
pub fn alias_for(title: &str) -> String {
    let mut alias = String::new();
    for c in title.trim().chars() {
        if c.is_alphanumeric() {
            alias.extend(c.to_lowercase());
        } else if !alias.ends_with('-') && !alias.is_empty() {
            alias.push('-');
        }
    }
    alias.trim_end_matches('-').to_string()
}

/// The place above (`up`) or below `index` in a list of `len`, if any.
pub(super) fn step(index: usize, up: bool, len: usize) -> Option<usize> {
    if up {
        index.checked_sub(1)
    } else {
        Some(index + 1).filter(|to| *to < len)
    }
}

/// `base`, or `base-2`, `base-3`… whichever `taken` does not hold.
pub fn unique(base: &str, taken: impl Fn(&str) -> bool) -> String {
    super::ids::numbered(base, "-", taken)
}

/// Every tool and flyout id of `file`.
fn ids(file: &CuiFile) -> Vec<String> {
    let mut out = Vec::new();
    for toolbar in &file.toolbars {
        for item in &toolbar.items {
            match item {
                ToolbarItem::Tool(tool) => out.push(tool.id.clone()),
                ToolbarItem::Flyout(flyout) => out.push(flyout.id.clone()),
                _ => {}
            }
        }
    }
    out
}

/// A fresh id for an item of toolbar `alias`.
pub fn fresh_id(resolved: &CuiFile, alias: &str, what: &str) -> String {
    let taken = ids(resolved);
    unique(&format!("{alias}.{}", alias_for(what)), |id| {
        taken.iter().any(|known| known == id)
    })
}

/// The user's copy of toolbar `alias`, made from the one in effect the
/// first time it is edited.
fn own<'u>(
    user: &'u mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
) -> Result<&'u mut Toolbar, EditError> {
    if let Some(index) = user
        .toolbars
        .iter()
        .position(|t| t.alias.eq_ignore_ascii_case(alias))
    {
        return Ok(&mut user.toolbars[index]);
    }
    let copy = resolved.toolbar(alias).cloned().ok_or(EditError::Missing)?;
    user.toolbars.push(copy);
    user.toolbars.last_mut().ok_or(EditError::Missing)
}

/// A fresh ID for a toolbar titled `title`.
pub(super) fn fresh_toolbar_uid(user: &CuiFile, resolved: &CuiFile, title: &str) -> String {
    super::ids::new_id(super::ids::IdKind::Toolbar, title, |id| {
        let alias = super::ids::toolbar_alias(id);
        resolved.toolbar(id).is_some()
            || resolved.toolbar(&alias).is_some()
            || user
                .toolbars
                .iter()
                .any(|t| t.alias.eq_ignore_ascii_case(&alias))
    })
}

/// A new, empty toolbar named `title`, floating and shown: its alias.
pub fn append_toolbar(
    user: &mut CuiFile,
    resolved: &CuiFile,
    title: &str,
) -> Result<String, EditError> {
    if !valid_title(title) {
        return Err(EditError::BadTitle);
    }
    let uid = fresh_toolbar_uid(user, resolved, title);
    let alias = super::ids::toolbar_alias(&uid);
    user.toolbars.push(Toolbar {
        alias: alias.clone(),
        uid,
        title: title.trim().to_string(),
        pos: ToolbarPos::Floating,
        display: true,
        ..Toolbar::default()
    });
    Ok(alias)
}

/// Put `item` into toolbar `alias` at `index` (the end when past it).
pub fn insert_item(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    index: usize,
    item: ToolbarItem,
) -> Result<usize, EditError> {
    let toolbar = own(user, resolved, alias)?;
    let index = index.min(toolbar.items.len());
    toolbar.items.insert(index, item);
    if toolbar.has_control() {
        toolbar.rows = 1;
    }
    Ok(index)
}

/// A tool running `command`, titled `title`, with a fresh id.
pub fn new_tool(resolved: &CuiFile, alias: &str, title: &str, command: &str) -> ToolbarItem {
    ToolbarItem::Tool(Tool {
        id: fresh_id(resolved, alias, title),
        title: title.to_string(),
        command: command.to_string(),
        ..Tool::default()
    })
}

/// A flyout opening toolbar `target`, with a fresh id.
pub fn new_flyout(resolved: &CuiFile, alias: &str, target: &str) -> ToolbarItem {
    let title = resolved
        .toolbar(target)
        .map_or_else(|| target.to_string(), |t| t.title.clone());
    ToolbarItem::Flyout(Flyout {
        id: fresh_id(resolved, alias, &format!("fly-{target}")),
        title,
        target: target.to_string(),
        own_icon: None,
    })
}

/// A control item.
pub fn new_control(kind: ControlKind) -> ToolbarItem {
    ToolbarItem::Control(kind, None)
}

/// Take item `index` out of toolbar `alias`.
pub fn delete_item(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    index: usize,
) -> Result<ToolbarItem, EditError> {
    let toolbar = own(user, resolved, alias)?;
    if index >= toolbar.items.len() {
        return Err(EditError::Missing);
    }
    Ok(toolbar.items.remove(index))
}

/// Move item `index` of toolbar `alias` one place up (`up`) or down; its
/// new index.
pub fn move_item(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    index: usize,
    up: bool,
) -> Result<usize, EditError> {
    let toolbar = own(user, resolved, alias)?;
    let len = toolbar.items.len();
    if index >= len {
        return Err(EditError::Missing);
    }
    let to = step(index, up, len).ok_or(EditError::Missing)?;
    toolbar.items.swap(index, to);
    Ok(to)
}

/// Move item `from` of toolbar `from_alias` to toolbar `to_alias`: into
/// the place of its item `to` (it lands after that item when it comes from
/// above it in the same toolbar, else before), or at its end with no `to`.
/// Its new index.
pub fn move_item_to(
    user: &mut CuiFile,
    resolved: &CuiFile,
    from_alias: &str,
    from: usize,
    to_alias: &str,
    to: Option<usize>,
) -> Result<usize, EditError> {
    let same = from_alias.eq_ignore_ascii_case(to_alias);
    if same && to == Some(from) {
        return Err(EditError::Missing);
    }
    let item = delete_item(user, resolved, from_alias, from)?;
    let target = own(user, resolved, to_alias)?;
    let at = to.map_or(target.items.len(), |to| to.min(target.items.len()));
    target.items.insert(at, item);
    if target.has_control() {
        target.rows = 1;
    }
    Ok(at)
}

/// Replace item `index` of toolbar `alias` (a property edit).
pub fn set_item(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    index: usize,
    item: ToolbarItem,
) -> Result<(), EditError> {
    let toolbar = own(user, resolved, alias)?;
    let slot = toolbar.items.get_mut(index).ok_or(EditError::Missing)?;
    *slot = item;
    Ok(())
}

/// Change toolbar `alias`'s own properties (title, position, rows…) to
/// those of `props`; its items stay. A new alias must be free.
pub fn set_toolbar(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    props: &Toolbar,
) -> Result<(), EditError> {
    if !valid_title(&props.title) {
        return Err(EditError::BadTitle);
    }
    let renamed = !props.alias.eq_ignore_ascii_case(alias);
    if renamed && (props.alias.trim().is_empty() || resolved.toolbar(&props.alias).is_some()) {
        return Err(EditError::AliasTaken);
    }
    let toolbar = own(user, resolved, alias)?;
    toolbar.alias = props.alias.trim().to_string();
    toolbar.title = props.title.trim().to_string();
    toolbar.pos = props.pos;
    toolbar.display = props.display;
    toolbar.rows = if toolbar.has_control() {
        1
    } else {
        props.rows.max(1)
    };
    toolbar.x = props.x;
    toolbar.y = props.y;
    Ok(())
}

/// Drop the user's override of toolbar `alias`: the one of the shipped or
/// a partial file (`below`, the files under the user's) shows again.
/// Answers whether there was one.
pub fn revert_toolbar(user: &mut CuiFile, below: &CuiFile, alias: &str) -> bool {
    if below.toolbar(alias).is_none() {
        return false;
    }
    let before = user.toolbars.len();
    user.toolbars
        .retain(|t| !t.alias.eq_ignore_ascii_case(alias));
    before != user.toolbars.len()
}

/// The shown names of the toolbars with a flyout button that opens toolbar
/// `alias`.
pub fn flyouts_to(resolved: &CuiFile, alias: &str) -> Vec<String> {
    resolved
        .toolbars
        .iter()
        .filter(|t| t.items.iter().any(|item| opens(item, alias)))
        .map(|t| crate::ui::toolbars::button::title(&t.title))
        .collect()
}

/// Whether `item` is a flyout button that opens toolbar `alias`.
pub fn opens(item: &ToolbarItem, alias: &str) -> bool {
    matches!(item, ToolbarItem::Flyout(f) if f.target.eq_ignore_ascii_case(alias))
}

/// Delete toolbar `alias` and the flyout buttons that open it. One of the
/// shipped file (`below`) stays marked as taken out: the buttons are left
/// out with it (see `merge::take_out_deleted`) and come back with it.
pub fn delete_toolbar(user: &mut CuiFile, below: &CuiFile, alias: &str) -> Result<(), EditError> {
    if let Some(shipped) = below.toolbar(alias) {
        user.toolbars
            .retain(|t| !t.alias.eq_ignore_ascii_case(alias));
        user.toolbars.push(Toolbar {
            alias: shipped.alias.clone(),
            uid: shipped.uid.clone(),
            title: shipped.title.clone(),
            deleted: true,
            ..Toolbar::default()
        });
        return Ok(());
    }
    let before = user.toolbars.len();
    user.toolbars
        .retain(|t| !t.alias.eq_ignore_ascii_case(alias));
    if before == user.toolbars.len() {
        return Err(EditError::Missing);
    }
    for toolbar in &mut user.toolbars {
        toolbar.items.retain(|item| !opens(item, alias));
    }
    Ok(())
}

// ── Menus ────────────────────────────────────────────────────────────────

/// Where in a menu: the top menu's alias, then the index at each level
/// (an empty path is the top menu itself).
pub type MenuPath = (String, Vec<usize>);

/// The user's copy of top menu `alias`: a menu-bar menu, or a right-click
/// menu (their aliases never meet).
fn own_menu<'u>(
    user: &'u mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
) -> Result<&'u mut super::Menu, EditError> {
    let shortcut = resolved.menu(alias).is_none() && resolved.shortcut_menu(alias).is_some();
    let list = if shortcut {
        &mut user.shortcut_menus
    } else {
        &mut user.menus
    };
    if let Some(index) = list
        .iter()
        .position(|m| m.alias.eq_ignore_ascii_case(alias))
    {
        return Ok(&mut list[index]);
    }
    let copy = resolved
        .menu(alias)
        .or_else(|| resolved.shortcut_menu(alias))
        .cloned()
        .ok_or(EditError::Missing)?;
    list.push(copy);
    list.last_mut().ok_or(EditError::Missing)
}

/// Whether `menu` or one of its submenus has ID `alias`.
pub fn has_menu(menu: &super::Menu, alias: &str) -> bool {
    menu.alias.eq_ignore_ascii_case(alias)
        || menu.items.iter().any(|item| match item {
            super::MenuItem::Sub(sub) => has_menu(sub, alias),
            _ => false,
        })
}

/// A top menu in effect: a menu-bar menu, or a right-click menu.
pub fn top_menu<'f>(resolved: &'f CuiFile, alias: &str) -> Option<&'f super::Menu> {
    resolved
        .menu(alias)
        .or_else(|| resolved.shortcut_menu(alias))
}

/// A new right-click menu `title` in `file` (the user's or a partial
/// file), showing for `aliases`: its ID.
pub fn append_context_menu(
    file: &mut CuiFile,
    resolved: &CuiFile,
    title: &str,
    aliases: Vec<String>,
) -> Result<String, EditError> {
    let title = title.trim();
    if !valid_title(&title.replace('&', "")) {
        return Err(EditError::BadTitle);
    }
    if aliases.is_empty() {
        return Err(EditError::Missing);
    }
    let taken = |id: &str| {
        let same = |m: &super::Menu| m.alias.eq_ignore_ascii_case(id);
        resolved.shortcut_menus.iter().any(same)
            || resolved.menus.iter().any(same)
            || file.shortcut_menus.iter().any(same)
    };
    let id = super::ids::new_id(super::ids::IdKind::ShortcutMenu, title, taken);
    file.shortcut_menus.push(super::Menu {
        alias: id.clone(),
        title: title.to_string(),
        aliases,
        ..super::Menu::default()
    });
    Ok(id)
}

/// Right-click menu `key` shows for `aliases` from now on.
pub fn set_menu_aliases(
    user: &mut CuiFile,
    resolved: &CuiFile,
    key: &str,
    aliases: Vec<String>,
) -> Result<(), EditError> {
    if aliases.is_empty() {
        return Err(EditError::Missing);
    }
    let menu = own_menu(user, resolved, key)?;
    // Its own alias alone: known by it, as before.
    menu.aliases = match aliases.as_slice() {
        [one] if one.eq_ignore_ascii_case(&menu.alias) => Vec::new(),
        _ => aliases,
    };
    Ok(())
}

/// The items list that holds the entry at `path` (the menu itself for a
/// one-step path), and the entry's index in it.
fn menu_slot<'m>(
    menu: &'m mut super::Menu,
    path: &[usize],
) -> Result<(&'m mut Vec<super::MenuItem>, usize), EditError> {
    let (last, parents) = path.split_last().ok_or(EditError::Missing)?;
    let mut items = &mut menu.items;
    for &index in parents {
        match items.get_mut(index) {
            Some(super::MenuItem::Sub(sub)) => items = &mut sub.items,
            _ => return Err(EditError::Missing),
        }
    }
    Ok((items, *last))
}

/// The entry at `path` of the menus in effect.
pub fn menu_entry<'f>(resolved: &'f CuiFile, path: &MenuPath) -> Option<&'f super::MenuItem> {
    let menu = top_menu(resolved, &path.0)?;
    let mut items = &menu.items;
    let (last, parents) = path.1.split_last()?;
    for &index in parents {
        match items.get(index)? {
            super::MenuItem::Sub(sub) => items = &sub.items,
            _ => return None,
        }
    }
    items.get(*last)
}

/// A fresh ID for a menu-bar menu titled `plain` (without `&`).
pub(super) fn fresh_menu_alias(user: &CuiFile, resolved: &CuiFile, plain: &str) -> String {
    super::ids::new_id(super::ids::IdKind::Menu, plain, |a| {
        top_menu(resolved, a).is_some()
            || resolved.menus.iter().any(|m| has_menu(m, a))
            || user.menus.iter().any(|m| m.alias.eq_ignore_ascii_case(a))
    })
}

/// A new top menu named `title` at the end of the menu bar: its alias.
pub fn append_menu(
    user: &mut CuiFile,
    resolved: &CuiFile,
    title: &str,
) -> Result<String, EditError> {
    let plain = title.replace('&', "");
    if !valid_title(&plain) {
        return Err(EditError::BadTitle);
    }
    let alias = fresh_menu_alias(user, resolved, &plain);
    user.menus.push(super::Menu {
        alias: alias.clone(),
        title: title.trim().to_string(),
        ..super::Menu::default()
    });
    Ok(alias)
}

/// Put `entry` after the one at `path` (into a submenu or top menu at its
/// end when `path` names it): the new entry's path.
pub fn insert_menu_entry(
    user: &mut CuiFile,
    resolved: &CuiFile,
    path: &MenuPath,
    entry: super::MenuItem,
) -> Result<MenuPath, EditError> {
    let into_container =
        path.1.is_empty() || matches!(menu_entry(resolved, path), Some(super::MenuItem::Sub(_)));
    let menu = own_menu(user, resolved, &path.0)?;
    let mut new_path = path.1.clone();
    if into_container {
        let items = if path.1.is_empty() {
            &mut menu.items
        } else {
            let (items, index) = menu_slot(menu, &path.1)?;
            match items.get_mut(index) {
                Some(super::MenuItem::Sub(sub)) => &mut sub.items,
                _ => return Err(EditError::Missing),
            }
        };
        new_path.push(items.len());
        items.push(entry);
    } else {
        let (items, index) = menu_slot(menu, &path.1)?;
        let at = (index + 1).min(items.len());
        items.insert(at, entry);
        if let Some(last) = new_path.last_mut() {
            *last = at;
        }
    }
    Ok((path.0.clone(), new_path))
}

/// Take the entry at `path` out (a top menu with an empty path).
pub fn delete_menu_entry(
    user: &mut CuiFile,
    resolved: &CuiFile,
    path: &MenuPath,
) -> Result<(), EditError> {
    if path.1.is_empty() {
        let main = super::main_cui();
        let same = |m: &super::Menu| m.alias.eq_ignore_ascii_case(&path.0);
        let shortcut = resolved.menu(&path.0).is_none();
        let (list, shipped, found) = if shortcut {
            (
                &mut user.shortcut_menus,
                main.shortcut_menus.iter().any(same),
                resolved.shortcut_menus.iter().find(|m| same(m)),
            )
        } else {
            (
                &mut user.menus,
                main.menu(&path.0).is_some(),
                resolved.menu(&path.0),
            )
        };
        // A menu of the main or a partial file (one the user's file does
        // not make) stays marked as taken out.
        let own = list.iter().any(same);
        let found = found.ok_or(EditError::Missing)?;
        list.retain(|m| !same(m));
        if shipped || !own {
            list.push(super::Menu {
                alias: found.alias.clone(),
                title: found.title.clone(),
                aliases: found.aliases.clone(),
                deleted: true,
                ..super::Menu::default()
            });
        }
        return Ok(());
    }
    let menu = own_menu(user, resolved, &path.0)?;
    let (items, index) = menu_slot(menu, &path.1)?;
    if index >= items.len() {
        return Err(EditError::Missing);
    }
    items.remove(index);
    Ok(())
}

/// Move the entry at `path` up or down among its siblings: its new path.
pub fn move_menu_entry(
    user: &mut CuiFile,
    resolved: &CuiFile,
    path: &MenuPath,
    up: bool,
) -> Result<MenuPath, EditError> {
    let menu = own_menu(user, resolved, &path.0)?;
    let (items, index) = menu_slot(menu, &path.1)?;
    let to = step(index, up, items.len()).ok_or(EditError::Missing)?;
    items.swap(index, to);
    let mut new_path = path.1.clone();
    if let Some(last) = new_path.last_mut() {
        *last = to;
    }
    Ok((path.0.clone(), new_path))
}

/// Move the entry at `from` to `to`: into a submenu or top menu `to`
/// names (at its end), else into the place of the entry at `to` (after it
/// when it comes from above it among the same siblings, else before). A
/// submenu never goes into itself. Its new path.
pub fn move_menu_entry_to(
    user: &mut CuiFile,
    resolved: &CuiFile,
    from: &MenuPath,
    to: &MenuPath,
) -> Result<MenuPath, EditError> {
    let same_menu = from.0.eq_ignore_ascii_case(&to.0);
    if from.1.is_empty() || (same_menu && to.1.starts_with(&from.1)) {
        return Err(EditError::Missing);
    }
    let into = to.1.is_empty() || matches!(menu_entry(resolved, to), Some(super::MenuItem::Sub(_)));
    let entry = menu_entry(resolved, from)
        .cloned()
        .ok_or(EditError::Missing)?;
    delete_menu_entry(user, resolved, from)?;
    // The target's path once `from` is out: an index after it among the
    // same siblings, at any depth along `to`, is one less.
    let mut target = to.1.clone();
    if same_menu {
        let depth = from.1.len() - 1;
        if target.len() > depth
            && target[..depth] == from.1[..depth]
            && target[depth] > from.1[depth]
        {
            target[depth] -= 1;
        }
    }
    let menu = own_menu(user, resolved, &to.0)?;
    let mut new_path = target.clone();
    if into {
        let items = if target.is_empty() {
            &mut menu.items
        } else {
            let (items, index) = menu_slot(menu, &target)?;
            match items.get_mut(index) {
                Some(super::MenuItem::Sub(sub)) => &mut sub.items,
                _ => return Err(EditError::Missing),
            }
        };
        new_path.push(items.len());
        items.push(entry);
    } else {
        let (items, index) = menu_slot(menu, &target)?;
        // Taking the target's place: after it when it moved up a place.
        let moved_down = same_menu
            && target.len() == from.1.len()
            && target[..target.len() - 1] == from.1[..from.1.len() - 1]
            && to.1[to.1.len() - 1] > from.1[from.1.len() - 1];
        let at = if moved_down { index + 1 } else { index }.min(items.len());
        items.insert(at, entry);
        if let Some(last) = new_path.last_mut() {
            *last = at;
        }
    }
    Ok((to.0.clone(), new_path))
}

/// Replace the entry at `path` (a property edit); with an empty path, the
/// top menu's title.
pub fn set_menu_entry(
    user: &mut CuiFile,
    resolved: &CuiFile,
    path: &MenuPath,
    entry: super::MenuItem,
) -> Result<(), EditError> {
    let menu = own_menu(user, resolved, &path.0)?;
    let (items, index) = menu_slot(menu, &path.1)?;
    let slot = items.get_mut(index).ok_or(EditError::Missing)?;
    *slot = entry;
    Ok(())
}

/// Rename top menu `alias`.
pub fn set_menu_title(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    title: &str,
) -> Result<(), EditError> {
    if !valid_title(&title.replace('&', "")) {
        return Err(EditError::BadTitle);
    }
    own_menu(user, resolved, alias)?.title = title.trim().to_string();
    Ok(())
}

/// Drop the user's override of top menu `alias`.
pub fn revert_menu(user: &mut CuiFile, alias: &str) -> bool {
    let before = user.menus.len() + user.shortcut_menus.len();
    user.menus.retain(|m| !m.alias.eq_ignore_ascii_case(alias));
    user.shortcut_menus
        .retain(|m| !m.alias.eq_ignore_ascii_case(alias));
    before != user.menus.len() + user.shortcut_menus.len()
}

// ── Quick Access Toolbar ─────────────────────────────────────────────────

fn own_qat<'u>(user: &'u mut CuiFile, resolved: &CuiFile) -> &'u mut Vec<ToolbarItem> {
    if user.qat.is_none() {
        user.qat = Some(resolved.qat.clone().unwrap_or_default());
    }
    &mut user.qat.get_or_insert_with(Default::default).items
}

/// Put `item` into the QAT after `after` (at the end without one).
pub fn insert_qat(
    user: &mut CuiFile,
    resolved: &CuiFile,
    after: Option<usize>,
    item: ToolbarItem,
) -> usize {
    let items = own_qat(user, resolved);
    let at = after.map_or(items.len(), |i| (i + 1).min(items.len()));
    items.insert(at, item);
    at
}

/// Take QAT item `index` out.
pub fn delete_qat(user: &mut CuiFile, resolved: &CuiFile, index: usize) -> Result<(), EditError> {
    let items = own_qat(user, resolved);
    if index >= items.len() {
        return Err(EditError::Missing);
    }
    items.remove(index);
    Ok(())
}

/// Put `item` in the place of QAT item `index`.
pub fn replace_qat(
    user: &mut CuiFile,
    resolved: &CuiFile,
    index: usize,
    item: ToolbarItem,
) -> Result<(), EditError> {
    let slot = own_qat(user, resolved)
        .get_mut(index)
        .ok_or(EditError::Missing)?;
    *slot = item;
    Ok(())
}

/// Move QAT item `index` up or down: its new index.
pub fn move_qat(
    user: &mut CuiFile,
    resolved: &CuiFile,
    index: usize,
    up: bool,
) -> Result<usize, EditError> {
    let items = own_qat(user, resolved);
    let to = step(index, up, items.len()).ok_or(EditError::Missing)?;
    items.swap(index, to);
    Ok(to)
}

/// Move QAT item `from` into the place of item `to`: its new index.
pub fn move_qat_to(
    user: &mut CuiFile,
    resolved: &CuiFile,
    from: usize,
    to: usize,
) -> Result<usize, EditError> {
    let items = own_qat(user, resolved);
    if from >= items.len() || to >= items.len() || from == to {
        return Err(EditError::Missing);
    }
    let item = items.remove(from);
    items.insert(to, item);
    Ok(to)
}

/// The QAT as shipped again.
pub fn revert_qat(user: &mut CuiFile) -> bool {
    user.qat.take().is_some()
}

// ── Workspaces ───────────────────────────────────────────────────────────

/// Change workspace `name` with `change` (the user's copy).
pub fn edit_workspace(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    change: impl FnOnce(&mut super::Workspace),
) -> Result<(), EditError> {
    // As it is in effect: with the menus and tabs that came since its
    // lists were written, which the edit's lists then know of.
    let copy = resolved
        .workspace(name)
        .cloned()
        .ok_or(EditError::Missing)?;
    let index = match user
        .workspaces
        .iter()
        .position(|w| w.name.eq_ignore_ascii_case(name))
    {
        Some(index) => {
            user.workspaces[index] = copy;
            index
        }
        None => {
            user.workspaces.push(copy);
            user.workspaces.len() - 1
        }
    };
    change(&mut user.workspaces[index]);
    stamp_known(&mut user.workspaces[index], resolved);
    Ok(())
}

/// What `workspace`'s menu and ribbon tab lists know of, as they are
/// written now: every menu and tab there is (see `merge::add_newer`), and
/// whether its tabs are still those it comes with.
pub fn stamp_known(workspace: &mut super::Workspace, resolved: &CuiFile) {
    workspace.known_menus = match workspace.menus {
        Some(_) => resolved.menus.iter().map(|m| m.alias.clone()).collect(),
        None => Vec::new(),
    };
    workspace.follows_tabs = super::merge::has_shipped_list(workspace, &resolved.shipped_lists);
    // Without the tabs that come with OCS (not told yet), what it knew
    // stays: else every one of them would look new later.
    if resolved.shipped_tabs.is_empty() && workspace.ribbon_tabs.is_some() {
        return;
    }
    workspace.known_tabs = match workspace.ribbon_tabs {
        Some(_) => resolved
            .shipped_tabs
            .iter()
            .cloned()
            .chain(resolved.ribbon_tabs.iter().map(|t| t.alias.clone()))
            .collect(),
        None => Vec::new(),
    };
}

#[cfg(test)]
mod tests {
    use super::super::main_cui;
    use super::super::merge::Cui;
    use super::super::Tristate;
    use super::*;

    fn resolved(user: &CuiFile) -> CuiFile {
        Cui::new(main_cui().clone(), Vec::new(), user.clone())
            .resolved()
            .clone()
    }

    #[test]
    fn a_new_toolbar_gets_items_in_order() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        let alias = append_toolbar(&mut user, &r, "My Toolbar").unwrap();
        assert_eq!(alias, "TB_MyToolbar");
        assert_eq!(
            append_toolbar(&mut user, &r, "Bad/Name"),
            Err(EditError::BadTitle)
        );
        let r = resolved(&user);
        let line = new_tool(&r, &alias, "Line", "LINE");
        insert_item(&mut user, &r, &alias, 0, line).unwrap();
        let r = resolved(&user);
        insert_item(&mut user, &r, &alias, 9, ToolbarItem::Separator).unwrap();
        let r = resolved(&user);
        let zoom = new_flyout(&r, &alias, "TB_FlyZoom");
        insert_item(&mut user, &r, &alias, 1, zoom).unwrap();
        let r = resolved(&user);
        insert_item(&mut user, &r, &alias, 3, new_control(ControlKind::Layer)).unwrap();
        let toolbar = resolved(&user).toolbar("TB_MyToolbar").cloned().unwrap();
        assert!(matches!(toolbar.items[0], ToolbarItem::Tool(_)));
        assert!(matches!(toolbar.items[1], ToolbarItem::Flyout(_)));
        assert!(matches!(toolbar.items[2], ToolbarItem::Separator));
        assert!(matches!(
            toolbar.items[3],
            ToolbarItem::Control(ControlKind::Layer, None)
        ));

        // Move up and down, delete.
        let r = resolved(&user);
        assert_eq!(move_item(&mut user, &r, &alias, 1, true), Ok(0));
        let r = resolved(&user);
        assert_eq!(
            move_item(&mut user, &r, &alias, 0, true),
            Err(EditError::Missing)
        );
        let r = resolved(&user);
        assert!(matches!(
            delete_item(&mut user, &r, &alias, 0),
            Ok(ToolbarItem::Flyout(_))
        ));
        assert_eq!(resolved(&user).toolbar(&alias).unwrap().items.len(), 3);

        // A toolbar of the user's own can be deleted.
        assert_eq!(delete_toolbar(&mut user, main_cui(), &alias), Ok(()));
        assert!(resolved(&user).toolbar(&alias).is_none());
    }

    #[test]
    fn a_shipped_toolbar_is_overridden_and_reverted() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        let before = r.toolbar("TB_Draw").unwrap().items.len();
        insert_item(&mut user, &r, "TB_Draw", 0, ToolbarItem::Separator).unwrap();
        assert_eq!(user.toolbars.len(), 1, "the whole toolbar is copied");
        assert_eq!(
            resolved(&user).toolbar("TB_Draw").unwrap().items.len(),
            before + 1
        );
        assert_eq!(delete_toolbar(&mut user, main_cui(), "TB_Draw"), Ok(()));
        assert!(resolved(&user).toolbar("TB_Draw").is_none());
        assert!(revert_toolbar(&mut user, main_cui(), "TB_Draw"));
        assert_eq!(
            resolved(&user).toolbar("TB_Draw").unwrap().items.len(),
            before
        );
    }

    #[test]
    fn toolbar_properties_and_a_unique_alias() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        let alias = append_toolbar(&mut user, &r, "Mine").unwrap();
        let r = resolved(&user);
        let mut props = r.toolbar(&alias).unwrap().clone();
        props.alias = "TB_Draw".into();
        assert_eq!(
            set_toolbar(&mut user, &r, &alias, &props),
            Err(EditError::AliasTaken)
        );
        props.alias = "mine-2".into();
        props.title = "Mine Two".into();
        props.rows = 3;
        props.pos = ToolbarPos::Left;
        set_toolbar(&mut user, &r, &alias, &props).unwrap();
        let t = resolved(&user).toolbar("mine-2").cloned().unwrap();
        assert_eq!(
            (t.title.as_str(), t.rows, t.pos),
            ("Mine Two", 3, ToolbarPos::Left)
        );
        // A control keeps it to one row.
        let r = resolved(&user);
        insert_item(&mut user, &r, "mine-2", 0, new_control(ControlKind::Color)).unwrap();
        assert_eq!(resolved(&user).toolbar("mine-2").unwrap().rows, 1);
        // Was `a_new_item_gets_an_id_no_other_has`.
        {
            let r = resolved(&CuiFile::default());
            let ToolbarItem::Tool(tool) = new_tool(&r, "TB_FlyCircle", "Circle", "CIRCLE") else {
                panic!()
            };
            // fly-circle.circle is taken by the shipped flyout's tool.
            assert_eq!(tool.id, "TB_FlyCircle.circle-2");
        }
    }

    #[test]
    fn menus_take_items_submenus_and_moves() {
        use super::super::MenuItem;
        let mut user = CuiFile::default();
        let r = resolved(&user);
        let file_len = r.menu("mnFile").unwrap().items.len();
        // After the first File item.
        let path = ("mnFile".to_string(), vec![0]);
        let tool = MenuItem::Item(super::super::Tool {
            id: "x".into(),
            title: "PDF export".into(),
            command: "EXPORTPDF".into(),
            ..Default::default()
        });
        let at = insert_menu_entry(&mut user, &r, &path, tool).unwrap();
        assert_eq!(at.1, [1]);
        let r = resolved(&user);
        assert_eq!(r.menu("mnFile").unwrap().items.len(), file_len + 1);
        assert!(matches!(menu_entry(&r, &at), Some(MenuItem::Item(t))
            if crate::ui::cui::xml::plain_line(&t.command) == "EXPORTPDF"));
        // Into a submenu.
        let sub = insert_menu_entry(
            &mut user,
            &r,
            &("mnFile".into(), vec![]),
            MenuItem::Sub(Default::default()),
        )
        .unwrap();
        let r = resolved(&user);
        let inner = insert_menu_entry(&mut user, &r, &sub, MenuItem::Separator).unwrap();
        assert_eq!(inner.1, [sub.1[0], 0]);
        let r = resolved(&user);
        let moved = move_menu_entry(&mut user, &r, &at, true).unwrap();
        assert_eq!(moved.1, [0]);
        let r = resolved(&user);
        delete_menu_entry(&mut user, &r, &moved).unwrap();
        // A shipped menu deleted stays marked as taken out: gone from the
        // menus until reverted.
        let r = resolved(&user);
        delete_menu_entry(&mut user, &r, &("mnFile".into(), vec![])).unwrap();
        assert!(user.menu("mnFile").is_some_and(|m| m.deleted));
        assert!(resolved(&user).menu("mnFile").is_none());
        assert!(revert_menu(&mut user, "mnFile"));
        assert!(resolved(&user).menu("mnFile").is_some());
        let r = resolved(&user);
        let alias = append_menu(&mut user, &r, "&Mine").unwrap();
        assert_eq!(alias, "mnMine");
    }

    #[test]
    fn the_qat_context_menu_and_workspaces_are_edited_as_copies() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        let shipped = r.qat.as_ref().unwrap().items.len();
        let at = insert_qat(&mut user, &r, None, new_control(ControlKind::Color));
        assert_eq!(at, shipped);
        assert_eq!(move_qat(&mut user, &r, at, true), Ok(at - 1));
        delete_qat(&mut user, &r, 0).unwrap();
        assert_eq!(user.qat.as_ref().unwrap().items.len(), shipped);
        assert!(revert_qat(&mut user));

        // A right-click menu is edited as a menu: its copy in the user's
        // file, reverted; an object menu of the user's is made and deleted,
        // a shipped one is not.
        let path = (super::super::shortcut::EDIT.to_string(), vec![0]);
        delete_menu_entry(&mut user, &r, &path).unwrap();
        assert!(user.shortcut_menu(super::super::shortcut::EDIT).is_some());
        assert!(user.menus.is_empty());
        assert!(revert_menu(&mut user, super::super::shortcut::EDIT));
        let r = resolved(&user);
        let alias =
            append_context_menu(&mut user, &r, "Circles", vec!["OBJECT_CIRCLE".into()]).unwrap();
        assert!(resolved(&user)
            .shortcut_menu("OBJECT_CIRCLE")
            .is_some_and(|m| m.alias == alias));
        // Its aliases change; one alone that is its ID needs no list.
        let r = resolved(&user);
        set_menu_aliases(
            &mut user,
            &r,
            &alias,
            vec!["OBJECT_CIRCLE".into(), "OBJECTS_CIRCLE".into()],
        )
        .unwrap();
        assert!(resolved(&user).shortcut_menu("OBJECTS_CIRCLE").is_some());
        let r = resolved(&user);
        assert_eq!(
            set_menu_aliases(&mut user, &r, &alias, Vec::new()),
            Err(EditError::Missing)
        );
        let r = resolved(&user);
        // A shipped one is marked as taken out.
        delete_menu_entry(&mut user, &r, &("OBJECT_HATCH".into(), Vec::new())).unwrap();
        assert!(user
            .shortcut_menu("OBJECT_HATCH")
            .is_some_and(|m| m.deleted));
        assert!(revert_menu(&mut user, "OBJECT_HATCH"));
        delete_menu_entry(&mut user, &r, &(alias, Vec::new())).unwrap();
        assert!(user.shortcut_menus.is_empty());
        let r = resolved(&user);

        edit_workspace(&mut user, &r, "classic", |w| w.ribbon = Tristate::On).unwrap();
        assert_eq!(
            resolved(&user).workspace("classic").unwrap().ribbon,
            Tristate::On
        );
    }

    /// A tree row dragged onto another takes its place: down a toolbar
    /// after it, up before it, onto a toolbar at its end; in the menus the
    /// same, and into a submenu at its end, never into itself; in the QAT
    /// the same.
    /// Every item keeps its place when it is replaced: the first one went
    /// to the end.
    #[test]
    fn a_replaced_qat_item_keeps_its_place() {
        let mut user = CuiFile::default();
        let r = main_cui();
        let shipped = r.qat.as_ref().expect("a QAT").items.clone();
        let item = new_control(ControlKind::Color);
        for index in [0, shipped.len() - 1] {
            user.qat = None;
            replace_qat(&mut user, r, index, item.clone()).expect("replaced");
            let mut wanted = shipped.clone();
            wanted[index] = item.clone();
            assert_eq!(user.qat.as_ref().expect("own").items, wanted);
        }
    }

    #[test]
    fn a_dragged_row_takes_the_place_it_is_dropped_on() {
        use super::super::MenuItem;
        let mut user = CuiFile::default();
        let r = resolved(&user);
        let ids = |user: &CuiFile, alias: &str| -> Vec<String> {
            resolved(user)
                .toolbar(alias)
                .unwrap()
                .items
                .iter()
                .map(|item| format!("{item:?}"))
                .collect()
        };
        let before = ids(&user, "TB_Draw");
        assert_eq!(
            move_item_to(&mut user, &r, "TB_Draw", 0, "TB_Draw", Some(2)),
            Ok(2)
        );
        let after = ids(&user, "TB_Draw");
        assert_eq!(after[2], before[0]);
        assert_eq!(after[1], before[2]);
        let r = resolved(&user);
        assert_eq!(
            move_item_to(&mut user, &r, "TB_Draw", 2, "TB_Draw", Some(0)),
            Ok(0)
        );
        assert_eq!(ids(&user, "TB_Draw"), before);
        let r = resolved(&user);
        let modify = r.toolbar("TB_Modify").unwrap().items.len();
        assert_eq!(
            move_item_to(&mut user, &r, "TB_Draw", 0, "TB_Modify", None),
            Ok(modify)
        );
        assert_eq!(ids(&user, "TB_Modify").last(), Some(&before[0]));
        let r = resolved(&user);
        assert!(move_item_to(&mut user, &r, "TB_Draw", 1, "TB_Draw", Some(1)).is_err());

        // Menus: down among siblings, then into a submenu.
        let r = resolved(&user);
        let title = |r: &CuiFile, path: &MenuPath| match menu_entry(r, path) {
            Some(MenuItem::Item(t)) => t.title.clone(),
            Some(MenuItem::Sub(s)) => s.title.clone(),
            _ => String::new(),
        };
        let first = title(&r, &("mnFile".into(), vec![0]));
        let to = move_menu_entry_to(
            &mut user,
            &r,
            &("mnFile".into(), vec![0]),
            &("mnFile".into(), vec![2]),
        )
        .unwrap();
        assert_eq!(to.1, [2]);
        assert_eq!(title(&resolved(&user), &to), first);
        let r = resolved(&user);
        let sub = insert_menu_entry(
            &mut user,
            &r,
            &("mnFile".into(), vec![]),
            MenuItem::Sub(super::super::Menu {
                title: "Sub".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let r = resolved(&user);
        let inside = move_menu_entry_to(&mut user, &r, &to, &sub).unwrap();
        assert_eq!(inside.1, [sub.1[0] - 1, 0]);
        assert_eq!(title(&resolved(&user), &inside), first);
        // A submenu does not go into itself.
        let r = resolved(&user);
        let sub_now = ("mnFile".to_string(), vec![sub.1[0] - 1]);
        assert!(move_menu_entry_to(&mut user, &r, &sub_now, &inside).is_err());

        // The QAT.
        let r = resolved(&user);
        let qat: Vec<String> = r
            .qat
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|i| format!("{i:?}"))
            .collect();
        assert_eq!(move_qat_to(&mut user, &r, 0, 1), Ok(1));
        let now: Vec<String> = resolved(&user)
            .qat
            .unwrap()
            .items
            .iter()
            .map(|i| format!("{i:?}"))
            .collect();
        assert_eq!(now[1], qat[0]);
        assert_eq!(now[0], qat[1]);
    }
}
