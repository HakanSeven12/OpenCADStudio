//! Duplicate in the Customize window: a toolbar, menu, right-click menu,
//! ribbon tab or ribbon panel in effect once more, as the user's own and
//! under a name of its own; a command in the file it is in. The one it is a
//! copy of stays as it is.

use super::command::CommandDef;
use super::edit::{fresh_menu_alias, fresh_toolbar_uid, top_menu, unique, EditError};
use super::edit_ribbon::{add_panel_copy, fresh_alias};
use super::edit_toolbox::{order_with, partial_of, set_order, set_partial_order, Files};
use super::ids::{new_command_id, new_id, toolbar_alias, IdKind};
use super::merge::group_alias;
use super::{CuiFile, Menu, MenuItem, Toolbar, ToolbarItem, ToolbarPos};

/// The name of a copy of `title`: `"<title> copy"`, in the user's language.
pub(super) fn copy_name(title: &str) -> String {
    crate::i18n::plain(crate::tr!("cui", "copied-name", name = title.trim()))
}

/// [`copy_name`], numbered when `taken` holds it.
fn copy_title(title: &str, taken: impl Fn(&str) -> bool) -> String {
    unique(&copy_name(title), taken)
}

/// A copy of toolbar `alias`, floating and shown as a new one is: its alias.
pub fn toolbar(user: &mut CuiFile, resolved: &CuiFile, alias: &str) -> Result<String, EditError> {
    let from = resolved.toolbar(alias).ok_or(EditError::Missing)?;
    let title = copy_title(&from.title, |title| {
        resolved
            .toolbars
            .iter()
            .any(|t| t.title.eq_ignore_ascii_case(title))
    });
    let uid = fresh_toolbar_uid(user, resolved, &title);
    let mut copy = Toolbar {
        alias: toolbar_alias(&uid),
        uid,
        title,
        pos: ToolbarPos::Floating,
        display: true,
        ..from.clone()
    };
    for (n, item) in copy.items.iter_mut().enumerate() {
        let id = format!("{}.{}", copy.alias, n + 1);
        match item {
            ToolbarItem::Tool(tool) => tool.id = id,
            ToolbarItem::Flyout(flyout) => flyout.id = id,
            ToolbarItem::Separator | ToolbarItem::Control(..) | ToolbarItem::Kept(_) => {}
        }
    }
    let alias = copy.alias.clone();
    user.toolbars.push(copy);
    Ok(alias)
}

/// Give the items of `menu`, and its submenus, IDs of their own, which
/// start with that of the copy, `alias`.
fn renumber(menu: &mut Menu, alias: &str, next: &mut usize) {
    for item in &mut menu.items {
        *next += 1;
        let id = format!("{alias}.{next}");
        match item {
            MenuItem::Item(tool) => tool.id = id,
            MenuItem::Sub(sub) => {
                sub.alias = id;
                renumber(sub, alias, next);
            }
            MenuItem::Separator | MenuItem::Kept(_) => {}
        }
    }
}

/// A copy of the menu-bar or right-click menu `alias`: its alias. A
/// right-click menu's copy shows for nothing yet, as two menus for one
/// thing would get in each other's way.
pub fn menu(user: &mut CuiFile, resolved: &CuiFile, alias: &str) -> Result<String, EditError> {
    let from = top_menu(resolved, alias).ok_or(EditError::Missing)?;
    let shortcut = resolved.menu(alias).is_none();
    let list = if shortcut {
        &resolved.shortcut_menus
    } else {
        &resolved.menus
    };
    let title = copy_title(&from.title, |title| {
        list.iter().any(|m| m.title.eq_ignore_ascii_case(title))
    });
    let mut copy = Menu {
        title,
        deleted: false,
        aliases: Vec::new(),
        ..from.clone()
    };
    copy.alias = if shortcut {
        new_id(IdKind::ShortcutMenu, &copy.title, |id| {
            top_menu(resolved, id).is_some() || user.shortcut_menu(id).is_some()
        })
    } else {
        fresh_menu_alias(user, resolved, &copy.title.replace('&', ""))
    };
    let alias = copy.alias.clone();
    renumber(&mut copy, &alias, &mut 0);
    if shortcut {
        user.shortcut_menus.push(copy);
    } else {
        user.menus.push(copy);
    }
    Ok(alias)
}

/// A copy of ribbon tab `alias`, with the same panels: its alias.
pub fn ribbon_tab(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
) -> Result<String, EditError> {
    let mut copy = resolved
        .ribbon_tab(alias)
        .cloned()
        .ok_or(EditError::Missing)?;
    let tabs = &resolved.ribbon_tabs;
    if !copy.tree_name.is_empty() {
        copy.tree_name = copy_title(&copy.tree_name, |name| {
            tabs.iter()
                .any(|t| t.tree_title().eq_ignore_ascii_case(name))
        });
    }
    copy.title = copy_title(&copy.title, |title| {
        tabs.iter().any(|t| t.title.eq_ignore_ascii_case(title))
    });
    // Two tabs with one key tip: the copy gets one made from its name.
    copy.keytip = String::new();
    copy.alias = fresh_alias(resolved, user, &copy.title, IdKind::RibbonTab);
    let alias = copy.alias.clone();
    user.ribbon_tabs.push(copy);
    Ok(alias)
}

/// A copy of ribbon panel `alias`: its alias. Its label on the ribbon stays
/// the same; its title in the tree tells the two apart.
pub fn ribbon_panel(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
) -> Result<String, EditError> {
    let mut copy = resolved
        .ribbon_panel(alias)
        .cloned()
        .ok_or(EditError::Missing)?;
    copy.tree_name = copy_title(copy.tree_title(), |name| {
        resolved
            .ribbon_panels
            .iter()
            .any(|p| p.tree_title().eq_ignore_ascii_case(name))
    });
    copy.launcher_anchor = String::new();
    copy.slide_id = String::new();
    Ok(add_panel_copy(user, resolved, &copy))
}

/// A copy of command `id`, right after it in its toolbox and in its file (one
/// of OCS's: in the user's): its resolved id. No key and no typed name go
/// along, as two commands cannot share one.
pub fn command(files: Files<'_>, resolved: &CuiFile, id: &str) -> Result<String, EditError> {
    let from = resolved.command(id).ok_or(EditError::Missing)?;
    let tools = resolved.toolbox_tools(&from.group);
    let at = tools.iter().position(|c| c.id.eq_ignore_ascii_case(id));
    let at = at.map(|at| at + 1);
    let title = if from.name.trim().is_empty() {
        from.shown_name()
    } else {
        from.name.clone()
    };
    let mut copy = CommandDef {
        name: copy_title(&title, |name| {
            tools.iter().any(|c| c.name.eq_ignore_ascii_case(name))
        }),
        cli: String::new(),
        ..from.clone()
    };
    let toolbox = from.group.as_str();
    let Some((index, own)) = partial_of(files.partials, id) else {
        let user = files.user;
        copy.id = new_command_id(id, |id| {
            resolved.command(id).is_some() || user.command(id).is_some()
        });
        let made = copy.id.clone();
        user.commands.push(copy);
        if !toolbox.trim().is_empty() {
            set_order(user, toolbox, order_with(resolved, toolbox, &made, at));
        }
        return Ok(made);
    };
    let partial = &mut files.partials[index];
    let group = partial.group.clone();
    copy.id = new_command_id(own, |id| {
        resolved.command(&group_alias(&group, id)).is_some() || partial.command(id).is_some()
    });
    let made = group_alias(&group, &copy.id);
    let local = super::merge::without_group(&group, toolbox).unwrap_or(toolbox);
    copy.group = local.to_string();
    partial.commands.push(copy);
    if !local.trim().is_empty() {
        let order = order_with(resolved, toolbox, &made, at);
        set_partial_order(partial, local, &order);
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::super::{main_cui, merge::Cui, ribbon::PanelItem, shortcut, xml};
    use super::*;

    fn menu_ids(menu: &Menu, out: &mut Vec<String>) {
        out.push(menu.alias.clone());
        for item in &menu.items {
            match item {
                MenuItem::Item(tool) => out.push(tool.id.clone()),
                MenuItem::Sub(sub) => menu_ids(sub, out),
                MenuItem::Separator | MenuItem::Kept(_) => {}
            }
        }
    }

    /// Every ID a copy of its own has to have: of the toolbars, menus, tabs
    /// and panels, and of the items of toolbars, menus and panels.
    fn ids(cui: &CuiFile) -> Vec<String> {
        let mut out = Vec::new();
        for toolbar in &cui.toolbars {
            out.push(toolbar.alias.clone());
            out.extend(toolbar.items.iter().filter_map(|item| match item {
                ToolbarItem::Tool(tool) => Some(tool.id.clone()),
                ToolbarItem::Flyout(flyout) => Some(flyout.id.clone()),
                _ => None,
            }));
        }
        for menu in cui.menus.iter().chain(&cui.shortcut_menus) {
            menu_ids(menu, &mut out);
        }
        out.extend(cui.ribbon_tabs.iter().map(|t| t.alias.clone()));
        for panel in &cui.ribbon_panels {
            out.push(panel.alias.clone());
            for item in panel.rows.iter().flat_map(|row| &row.items) {
                match item {
                    PanelItem::Button { tool, .. } => out.push(tool.id.clone()),
                    PanelItem::Split(split) => {
                        out.push(split.id.clone());
                        out.extend(split.tools.iter().map(|tool| tool.id.clone()));
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// Copies made twice, saved and read again: none shares an ID with
    /// another or with what it is a copy of, so an edit reaches one alone,
    /// and what comes with OCS stays as it is.
    #[test]
    fn a_copy_has_ids_of_its_own() {
        let resolved = |user: &CuiFile| {
            let cui = Cui::new(main_cui().clone(), Vec::new(), user.clone());
            cui.resolved().clone()
        };
        let mut user = CuiFile::default();
        let before = resolved(&user);
        let tab = &before.ribbon_tabs[0].alias;
        let with_split = before.ribbon_panels.iter().find(|panel| {
            let mut items = panel.rows.iter().flat_map(|row| &row.items);
            items.any(|item| matches!(item, PanelItem::Split(_)))
        });
        let panel = &with_split.unwrap().alias;
        type Make = fn(&mut CuiFile, &CuiFile, &str) -> Result<String, EditError>;
        let all: [(Make, &str); 5] = [
            (toolbar, "TB_Draw"),
            (menu, "mnFile"),
            (menu, shortcut::DEFAULT),
            (ribbon_tab, tab),
            (ribbon_panel, panel),
        ];
        for (make, from) in all.iter().chain(&all) {
            let now = resolved(&user);
            make(&mut user, &now, from).unwrap();
        }
        let user = xml::read(&xml::write(&user)).unwrap();
        let after = resolved(&user);
        assert_eq!(after.toolbar("TB_Draw"), before.toolbar("TB_Draw"));
        assert_eq!(after.menu("mnFile"), before.menu("mnFile"));
        assert_eq!(after.ribbon_tab(tab), before.ribbon_tab(tab));

        let mut copies = ids(&user);
        assert!(copies.len() > 10, "{copies:?}");
        let shipped = ids(&before);
        assert!(!copies.iter().any(|id| shipped.contains(id)), "{copies:?}");
        copies.sort();
        let twice: Vec<_> = copies.windows(2).filter(|two| two[0] == two[1]).collect();
        assert!(twice.is_empty(), "{twice:?}");
    }
}
