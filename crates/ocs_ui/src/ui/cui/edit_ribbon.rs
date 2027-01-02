//! Edits of the user's own ribbon panels and tabs in the Customize window.
//! As with toolbars, a panel or tab that comes from another file (My Tools,
//! a partial file's) is copied into the user's file whole the first time
//! it is edited, and changed there.

use super::edit::{alias_for, step, unique, EditError};
use super::ids::{new_id, IdKind};
use super::ribbon::{
    items_deep, row_at, row_at_mut, rows_of_mut, ButtonStyle, PanelItem, PanelRow, Part,
    RibbonPanelDef, RibbonTabDef, RowPath, SplitDef, SplitEntry, MY_TOOLS,
};
use super::ribbon::{ContextRule, TabRule};
use super::{CuiFile, Tool};

/// The user's copy of panel `alias`.
fn own_panel<'u>(
    user: &'u mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
) -> Result<&'u mut RibbonPanelDef, EditError> {
    if let Some(index) = user
        .ribbon_panels
        .iter()
        .position(|p| p.alias.eq_ignore_ascii_case(alias))
    {
        return Ok(&mut user.ribbon_panels[index]);
    }
    let copy = resolved
        .ribbon_panel(alias)
        .cloned()
        .ok_or(EditError::Missing)?;
    user.ribbon_panels.push(copy);
    user.ribbon_panels.last_mut().ok_or(EditError::Missing)
}

/// Tab `alias`'s panels in the order `order` (panel aliases) gives them:
/// the panels it names take the places those panels have, in its order;
/// the others keep theirs. In the user's copy of the tab, so every
/// workspace shows it.
pub fn order_tab_panels(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    order: &[String],
) -> Result<(), EditError> {
    let tab = own_tab(user, resolved, alias)?;
    let rank = |panel: &String| order.iter().position(|o| o.eq_ignore_ascii_case(panel));
    let slots: Vec<usize> = (0..tab.panels.len())
        .filter(|&i| rank(&tab.panels[i]).is_some())
        .collect();
    let mut listed: Vec<String> = slots.iter().map(|&i| tab.panels[i].clone()).collect();
    listed.sort_by_key(|p| rank(p));
    for (slot, panel) in slots.into_iter().zip(listed) {
        tab.panels[slot] = panel;
    }
    Ok(())
}

/// The tabs of `tabs` whose panels stand in another order than the shipped
/// file has them, with that order. Panels only one of the two has do not
/// count: the user added or removed them.
pub fn reordered_tabs(tabs: &[RibbonTabDef]) -> Vec<(&str, &'static [String])> {
    let common = |of: &[String], other: &[String]| -> Vec<String> {
        of.iter()
            .filter(|p| other.iter().any(|o| o.eq_ignore_ascii_case(p)))
            .map(|p| p.to_ascii_lowercase())
            .collect()
    };
    tabs.iter()
        .filter_map(|tab| {
            let shipped = super::main_cui().ribbon_tab(&tab.alias)?;
            let moved =
                common(&tab.panels, &shipped.panels) != common(&shipped.panels, &tab.panels);
            moved.then_some((tab.alias.as_str(), shipped.panels.as_slice()))
        })
        .collect()
}

/// Every tab's shipped panels in the order they were shipped in. A copy of
/// the user's that then is the shipped tab goes.
pub fn reset_panel_orders(user: &mut CuiFile, resolved: &CuiFile) {
    for (alias, order) in reordered_tabs(&resolved.ribbon_tabs) {
        let _ = order_tab_panels(user, resolved, alias, order);
        let shipped = super::main_cui().ribbon_tab(alias);
        user.ribbon_tabs
            .retain(|tab| !tab.alias.eq_ignore_ascii_case(alias) || Some(tab) != shipped);
    }
}

/// The user's copy of tab `alias`.
fn own_tab<'u>(
    user: &'u mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
) -> Result<&'u mut RibbonTabDef, EditError> {
    if let Some(index) = user
        .ribbon_tabs
        .iter()
        .position(|t| t.alias.eq_ignore_ascii_case(alias))
    {
        return Ok(&mut user.ribbon_tabs[index]);
    }
    let copy = resolved
        .ribbon_tab(alias)
        .cloned()
        .ok_or(EditError::Missing)?;
    user.ribbon_tabs.push(copy);
    user.ribbon_tabs.last_mut().ok_or(EditError::Missing)
}

/// A fresh ID for a panel or tab titled `title`.
pub fn fresh_alias(resolved: &CuiFile, user: &CuiFile, title: &str, kind: IdKind) -> String {
    new_id(kind, title, |alias| {
        resolved.ribbon_panel(alias).is_some()
            || resolved.ribbon_tab(alias).is_some()
            || user.ribbon_panel(alias).is_some()
            || user.ribbon_tab(alias).is_some()
    })
}

/// Every tool and flyout id of the panels in effect.
fn ids(resolved: &CuiFile) -> Vec<String> {
    let mut out = Vec::new();
    for item in resolved
        .ribbon_panels
        .iter()
        .flat_map(|panel| items_deep(&panel.rows))
    {
        match item {
            PanelItem::Button { tool, .. } => out.push(tool.id.clone()),
            PanelItem::Split(flyout) => {
                out.push(flyout.id.clone());
                out.extend(flyout.tools.iter().map(|t| t.id.clone()));
            }
            _ => {}
        }
    }
    out
}

/// A fresh id for a tool of panel `alias` running `command`.
pub fn fresh_tool_id(resolved: &CuiFile, alias: &str, command: &str) -> String {
    let taken = ids(resolved);
    let verb = alias_for(crate::ui::ribbon::command_verb(command));
    unique(&format!("{alias}.{verb}"), |id| {
        taken.iter().any(|k| k == id)
    })
}

/// A new panel titled `title`, with an empty first row and its
/// `<SLIDEOUT>` line: its alias.
pub fn new_panel(user: &mut CuiFile, resolved: &CuiFile, title: &str) -> String {
    let alias = fresh_alias(resolved, user, title, IdKind::RibbonPanel);
    user.ribbon_panels.push(RibbonPanelDef {
        alias: alias.clone(),
        title: title.to_string(),
        rows: vec![PanelRow::default()],
        slideout_from: Some(1),
        ..RibbonPanelDef::default()
    });
    alias
}

/// A copy of `panel` as a new panel of the user's (Duplicate, Paste): its
/// alias. Its tools and split buttons get ids of their own.
pub fn add_panel_copy(user: &mut CuiFile, resolved: &CuiFile, panel: &RibbonPanelDef) -> String {
    let alias = fresh_alias(resolved, user, &panel.title, IdKind::RibbonPanel);
    let mut copy = panel.clone();
    copy.alias = alias.clone();
    let mut taken = ids(resolved);
    fn own(name: &str, alias: &str, taken: &mut Vec<String>) -> String {
        let id = unique(&format!("{alias}.{}", alias_for(name)), |id| {
            taken.iter().any(|k| k == id)
        });
        taken.push(id.clone());
        id
    }
    fn fresh(tool: &mut Tool, alias: &str, taken: &mut Vec<String>) {
        tool.id = own(crate::ui::ribbon::command_verb(&tool.command), alias, taken);
    }
    fn renumber(rows: &mut [PanelRow], alias: &str, taken: &mut Vec<String>) {
        for item in rows.iter_mut().flat_map(|r| r.items.iter_mut()) {
            match item {
                PanelItem::Button { tool, .. } => fresh(tool, alias, taken),
                PanelItem::Split(flyout) => {
                    // Not as a tool of the list is named: a file names those
                    // anew when it is read.
                    let name = flyout.id.rsplit('.').next().unwrap_or_default();
                    let name = name.strip_prefix("list-").unwrap_or(name);
                    flyout.id = own(&format!("list {name}"), alias, taken);
                    for tool in &mut flyout.tools {
                        fresh(tool, alias, taken);
                    }
                }
                PanelItem::SubPanel(rows) => renumber(rows, alias, taken),
                PanelItem::Control { .. }
                | PanelItem::Separator
                | PanelItem::Spacer
                | PanelItem::Kept(_) => {}
            }
        }
    }
    renumber(&mut copy.rows, &alias, &mut taken);
    user.ribbon_panels.push(copy);
    alias
}

/// A new tab titled `title`, without panels: its alias.
pub fn new_tab(user: &mut CuiFile, resolved: &CuiFile, title: &str) -> String {
    let alias = fresh_alias(resolved, user, title, IdKind::RibbonTab);
    user.ribbon_tabs.push(RibbonTabDef {
        alias: alias.clone(),
        title: title.to_string(),
        ..RibbonTabDef::default()
    });
    alias
}

/// Delete panel `alias`, and take it off every tab. One of the shipped file
/// (among `elsewhere`) stays marked as taken out, and the tabs leave it out
/// (see `merge::take_out_deleted`): put back, it is where it was.
pub fn delete_panel(
    user: &mut CuiFile,
    resolved: &CuiFile,
    elsewhere: &[&CuiFile],
    alias: &str,
) -> Result<(), EditError> {
    if let Some(shipped) = elsewhere.iter().find_map(|file| file.ribbon_panel(alias)) {
        user.ribbon_panels
            .retain(|p| !p.alias.eq_ignore_ascii_case(alias));
        user.ribbon_panels.push(RibbonPanelDef {
            alias: shipped.alias.clone(),
            title: shipped.title.clone(),
            tree_name: shipped.tree_name.clone(),
            deleted: true,
            ..RibbonPanelDef::default()
        });
        return Ok(());
    }
    let before = user.ribbon_panels.len();
    user.ribbon_panels
        .retain(|p| !p.alias.eq_ignore_ascii_case(alias));
    if before == user.ribbon_panels.len() {
        return Err(EditError::Missing);
    }
    let holding: Vec<String> = resolved
        .ribbon_tabs
        .iter()
        .filter(|tab| tab.panels.iter().any(|p| p.eq_ignore_ascii_case(alias)))
        .map(|tab| tab.alias.clone())
        .collect();
    for tab in holding {
        own_tab(user, resolved, &tab)?
            .panels
            .retain(|p| !p.eq_ignore_ascii_case(alias));
    }
    Ok(())
}

/// Whether tab `alias` stays whatever the user does: My Tools, and those of
/// the shipped file (`main`) that come up by themselves, as while text is
/// edited.
pub fn tab_stays(main: &CuiFile, alias: &str) -> bool {
    alias.eq_ignore_ascii_case(MY_TOOLS)
        || main
            .tab_rules
            .iter()
            .any(|rule| rule.tabs.iter().any(|t| t.eq_ignore_ascii_case(alias)))
}

/// Delete tab `alias` (see [`tab_stays`]). One of the shipped file (among
/// `elsewhere`) stays marked as taken out, as a panel does.
pub fn delete_tab(
    user: &mut CuiFile,
    elsewhere: &[&CuiFile],
    alias: &str,
) -> Result<(), EditError> {
    if elsewhere.iter().any(|file| tab_stays(file, alias)) {
        return Err(EditError::Shipped);
    }
    if let Some(shipped) = elsewhere.iter().find_map(|file| file.ribbon_tab(alias)) {
        user.ribbon_tabs
            .retain(|t| !t.alias.eq_ignore_ascii_case(alias));
        user.ribbon_tabs.push(RibbonTabDef {
            alias: shipped.alias.clone(),
            title: shipped.title.clone(),
            tree_name: shipped.tree_name.clone(),
            deleted: true,
            ..RibbonTabDef::default()
        });
        return Ok(());
    }
    let before = user.ribbon_tabs.len();
    user.ribbon_tabs
        .retain(|t| !t.alias.eq_ignore_ascii_case(alias));
    if before == user.ribbon_tabs.len() {
        return Err(EditError::Missing);
    }
    for workspace in &mut user.workspaces {
        if let Some(tabs) = &mut workspace.ribbon_tabs {
            tabs.retain(|t| !t.id.eq_ignore_ascii_case(alias));
        }
    }
    Ok(())
}

/// Put panel `panel` on tab `tab` at `at` (the end when `None`), once:
/// where it is now.
pub fn tab_add_panel(
    user: &mut CuiFile,
    resolved: &CuiFile,
    tab: &str,
    panel: &str,
    at: Option<usize>,
) -> Result<usize, EditError> {
    if resolved.ribbon_panel(panel).is_none() && user.ribbon_panel(panel).is_none() {
        return Err(EditError::Missing);
    }
    let tab = own_tab(user, resolved, tab)?;
    if let Some(index) = tab
        .panels
        .iter()
        .position(|p| p.eq_ignore_ascii_case(panel))
    {
        return Ok(index);
    }
    let at = at.unwrap_or(tab.panels.len()).min(tab.panels.len());
    tab.panels.insert(at, panel.to_string());
    Ok(at)
}

/// Take the `index`th panel off tab `tab` (the panel stays).
pub fn tab_remove_panel(
    user: &mut CuiFile,
    resolved: &CuiFile,
    tab: &str,
    index: usize,
) -> Result<(), EditError> {
    let tab = own_tab(user, resolved, tab)?;
    if index >= tab.panels.len() {
        return Err(EditError::Missing);
    }
    tab.panels.remove(index);
    Ok(())
}

/// Move the `from`th panel of tab `tab` to `to`: where it lands.
pub fn tab_move_panel(
    user: &mut CuiFile,
    resolved: &CuiFile,
    tab: &str,
    from: usize,
    to: usize,
) -> Result<usize, EditError> {
    let tab = own_tab(user, resolved, tab)?;
    if from >= tab.panels.len() {
        return Err(EditError::Missing);
    }
    let panel = tab.panels.remove(from);
    let to = to.min(tab.panels.len());
    tab.panels.insert(to, panel);
    Ok(to)
}

/// Change panel `alias`.
pub fn set_panel(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    change: impl FnOnce(&mut RibbonPanelDef),
) -> Result<(), EditError> {
    change(own_panel(user, resolved, alias)?);
    Ok(())
}

/// Change tab `alias`.
pub fn set_tab(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    change: impl FnOnce(&mut RibbonTabDef),
) -> Result<(), EditError> {
    change(own_tab(user, resolved, alias)?);
    Ok(())
}

/// Where a new item goes for the picked `part`: after a picked item, at
/// the end of a picked row; else at the end of the last row (of the
/// slideout's first for the slideout line), made when missing.
fn place_for(panel: &mut RibbonPanelDef, part: Option<&Part>) -> (RowPath, usize) {
    match part {
        Some(Part::Item(path, index) | Part::Entry(path, index, _))
            if row_at(&panel.rows, path).is_some() =>
        {
            (path.clone(), index + 1)
        }
        Some(Part::Row(path)) => {
            if let Some(row) = row_at(&panel.rows, path) {
                return (path.clone(), row.items.len());
            }
            last_row(panel)
        }
        Some(Part::Slideout) => {
            let at = panel
                .slideout_from
                .unwrap_or(panel.rows.len())
                .min(panel.rows.len());
            if at == panel.rows.len() {
                panel.rows.push(PanelRow::default());
            }
            (vec![at], 0)
        }
        _ => last_row(panel),
    }
}

/// The slideout line after a row came in at `index`: one put above it
/// moves it down.
fn row_added(panel: &mut RibbonPanelDef, index: usize) {
    if let Some(from) = &mut panel.slideout_from {
        if index < *from {
            *from += 1;
        }
    }
}

/// The slideout line after row `index` went.
fn row_removed(panel: &mut RibbonPanelDef, index: usize) {
    if let Some(from) = &mut panel.slideout_from {
        if index < *from {
            *from -= 1;
        }
    }
}

/// The end of the last row always shown, made when there is none.
fn last_row(panel: &mut RibbonPanelDef) -> (RowPath, usize) {
    let main = panel.main_rows().len();
    if main == 0 {
        panel.rows.insert(0, PanelRow::default());
        if let Some(from) = &mut panel.slideout_from {
            *from += 1;
        }
        return (vec![0], 0);
    }
    let index = main - 1;
    (vec![index], panel.rows[index].items.len())
}

/// Put `item` into panel `alias` by the picked `part` (see `place_for`):
/// the new item's part.
pub fn insert_item(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    part: Option<&Part>,
    item: PanelItem,
) -> Result<Part, EditError> {
    let panel = own_panel(user, resolved, alias)?;
    let (path, at) = place_for(panel, part);
    let row = row_at_mut(&mut panel.rows, &path).ok_or(EditError::Missing)?;
    let at = at.min(row.items.len());
    row.items.insert(at, item);
    Ok(Part::Item(path, at))
}

/// A button running `command`, Large with text.
pub fn new_button(resolved: &CuiFile, alias: &str, title: &str, command: &str) -> PanelItem {
    PanelItem::Button {
        tool: Tool {
            id: fresh_tool_id(resolved, alias, command),
            title: title.to_string(),
            command: command.trim().to_string(),
            ..Tool::default()
        },
        style: ButtonStyle::LargeVertical,
    }
}

/// A new row after the picked `part`'s row (the slideout line: the
/// slideout's first row): its part.
pub fn new_row(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    part: Option<&Part>,
) -> Result<Part, EditError> {
    let panel = own_panel(user, resolved, alias)?;
    let path = match part {
        Some(Part::Row(path) | Part::Item(path, _) | Part::Entry(path, _, _)) => path.clone(),
        Some(Part::Slideout) => {
            let at = panel
                .slideout_from
                .unwrap_or(panel.rows.len())
                .min(panel.rows.len());
            panel.rows.insert(at, PanelRow::default());
            panel.slideout_from = Some(at);
            return Ok(Part::Row(vec![at]));
        }
        _ => {
            let at = panel.main_rows().len();
            panel.rows.insert(at, PanelRow::default());
            if let Some(from) = &mut panel.slideout_from {
                *from += 1;
            }
            return Ok(Part::Row(vec![at]));
        }
    };
    let top = path.len() == 1;
    let (rows, index) = rows_of_mut(&mut panel.rows, &path).ok_or(EditError::Missing)?;
    let at = (index + 1).min(rows.len());
    rows.insert(at, PanelRow::default());
    if top {
        row_added(panel, index);
    }
    let mut new_path = path;
    if let Some(last) = new_path.last_mut() {
        *last = at;
    }
    Ok(Part::Row(new_path))
}

/// Delete the picked `part`: an item, a row, the launcher, or the slideout
/// line (its rows join the rows always shown).
pub fn delete_part(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    part: &Part,
) -> Result<(), EditError> {
    let panel = own_panel(user, resolved, alias)?;
    match part {
        Part::Launcher => panel.launcher = None,
        Part::Slideout => panel.slideout_from = None,
        Part::Item(path, index) => {
            let row = row_at_mut(&mut panel.rows, path).ok_or(EditError::Missing)?;
            if *index >= row.items.len() {
                return Err(EditError::Missing);
            }
            row.items.remove(*index);
        }
        Part::Entry(path, index, entry) => {
            split_mut(panel, path, *index)?.with_entries(|entries| {
                if *entry < entries.len() {
                    entries.remove(*entry);
                    Ok(())
                } else {
                    Err(EditError::Missing)
                }
            })?;
        }
        Part::Row(path) => {
            let top = path.len() == 1;
            let (rows, index) = rows_of_mut(&mut panel.rows, path).ok_or(EditError::Missing)?;
            if index >= rows.len() {
                return Err(EditError::Missing);
            }
            rows.remove(index);
            if top {
                row_removed(panel, index);
            }
        }
    }
    Ok(())
}

/// Move the picked `part` up or down: an item within its row, a row among
/// its rows. A row moved across the `<SLIDEOUT>` line goes into or out of
/// the slideout. Where it lands.
pub fn move_part(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    part: &Part,
    up: bool,
) -> Result<Part, EditError> {
    let panel = own_panel(user, resolved, alias)?;
    match part {
        Part::Item(path, index) => {
            let row = row_at_mut(&mut panel.rows, path).ok_or(EditError::Missing)?;
            let to = step(*index, up, row.items.len()).ok_or(EditError::Missing)?;
            row.items.swap(*index, to);
            Ok(Part::Item(path.clone(), to))
        }
        Part::Row(path) if path.len() == 1 => {
            let index = path[0];
            if index >= panel.rows.len() {
                return Err(EditError::Missing);
            }
            // Over the slideout line first.
            if let Some(from) = &mut panel.slideout_from {
                if !up && index + 1 == *from {
                    *from -= 1;
                    return Ok(part.clone());
                }
                if up && index == *from {
                    *from += 1;
                    return Ok(part.clone());
                }
            }
            let to = step(index, up, panel.rows.len()).ok_or(EditError::Missing)?;
            panel.rows.swap(index, to);
            Ok(Part::Row(vec![to]))
        }
        Part::Row(path) => {
            let (rows, index) = rows_of_mut(&mut panel.rows, path).ok_or(EditError::Missing)?;
            let to = step(index, up, rows.len()).ok_or(EditError::Missing)?;
            rows.swap(index, to);
            let mut new_path = path.clone();
            if let Some(last) = new_path.last_mut() {
                *last = to;
            }
            Ok(Part::Row(new_path))
        }
        Part::Entry(path, index, entry) => {
            let to = split_mut(panel, path, *index)?.with_entries(|entries| {
                let to = step(*entry, up, entries.len())?;
                entries.swap(*entry, to);
                Some(to)
            });
            let to = to.ok_or(EditError::Missing)?;
            Ok(Part::Entry(path.clone(), *index, to))
        }
        Part::Launcher | Part::Slideout => Err(EditError::Missing),
    }
}

/// The split button that is item `index` of row `path` of `panel`.
fn split_mut<'p>(
    panel: &'p mut RibbonPanelDef,
    path: &[usize],
    index: usize,
) -> Result<&'p mut SplitDef, EditError> {
    match row_at_mut(&mut panel.rows, path).and_then(|row| row.items.get_mut(index)) {
        Some(PanelItem::Split(split)) => Ok(split),
        _ => Err(EditError::Missing),
    }
}

/// Put `entry` into the list of the split button that is item `index` of
/// row `path`: after entry `after`, at the end without one. Its part.
pub fn insert_entry(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    path: &[usize],
    index: usize,
    after: Option<usize>,
    entry: SplitEntry,
) -> Result<Part, EditError> {
    let panel = own_panel(user, resolved, alias)?;
    let at = split_mut(panel, path, index)?.with_entries(|entries| {
        let at = after.map_or(entries.len(), |after| (after + 1).min(entries.len()));
        entries.insert(at, entry);
        at
    });
    Ok(Part::Entry(path.to_vec(), index, at))
}

/// Entry `from` of a split button dragged onto entry `to` of the same
/// list: it takes its place. Where it lands.
pub fn move_entry_to(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    path: &[usize],
    index: usize,
    from: usize,
    to: usize,
) -> Result<Part, EditError> {
    let panel = own_panel(user, resolved, alias)?;
    let at = split_mut(panel, path, index)?.with_entries(|entries| {
        if from >= entries.len() {
            return None;
        }
        let entry = entries.remove(from);
        let at = to.min(entries.len());
        entries.insert(at, entry);
        Some(at)
    });
    let at = at.ok_or(EditError::Missing)?;
    Ok(Part::Entry(path.to_vec(), index, at))
}

/// Change the tool that is entry `entry` of a split button's list.
pub fn set_entry_tool(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    path: &[usize],
    index: usize,
    entry: usize,
    change: impl FnOnce(&mut Tool),
) -> Result<(), EditError> {
    let panel = own_panel(user, resolved, alias)?;
    split_mut(panel, path, index)?.with_entries(|entries| match entries.get_mut(entry) {
        Some(SplitEntry::Tool(tool)) => {
            change(tool);
            Ok(())
        }
        _ => Err(EditError::Missing),
    })
}

/// Item `from` of panel `alias` dragged onto `to` (an item: it takes its
/// place; a row: it goes at its end): where it lands.
pub fn move_item_to(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    from: &Part,
    to: &Part,
) -> Result<Part, EditError> {
    let Part::Item(from_path, from_index) = from else {
        return Err(EditError::Missing);
    };
    // An item cannot go into a sub-panel of its own.
    if let Part::Item(to_path, _) | Part::Row(to_path) = to {
        let mut inside = from_path.clone();
        inside.push(*from_index);
        if to_path.starts_with(&inside) {
            return Err(EditError::Missing);
        }
    }
    let panel = own_panel(user, resolved, alias)?;
    let item = {
        let row = row_at_mut(&mut panel.rows, from_path).ok_or(EditError::Missing)?;
        if *from_index >= row.items.len() {
            return Err(EditError::Missing);
        }
        row.items.remove(*from_index)
    };
    // A target past the item in its own row moved one place left.
    let shifted = |path: &RowPath| -> RowPath {
        let mut path = path.clone();
        let depth = from_path.len();
        if path.len() > depth && path[..depth] == from_path[..] && path[depth] > *from_index {
            path[depth] -= 1;
        }
        path
    };
    let (to_path, at) = match to {
        Part::Item(path, index) => (shifted(path), *index),
        Part::Row(path) => {
            let path = shifted(path);
            let len = row_at(&panel.rows, &path).map_or(0, |row| row.items.len());
            (path, len)
        }
        _ => {
            let (path, at) = last_row(panel);
            (path, at)
        }
    };
    let Some(row) = row_at_mut(&mut panel.rows, &to_path) else {
        // Put it back where it was.
        if let Some(row) = row_at_mut(&mut panel.rows, from_path) {
            row.items.insert((*from_index).min(row.items.len()), item);
        }
        return Err(EditError::Missing);
    };
    let at = at.min(row.items.len());
    row.items.insert(at, item);
    Ok(Part::Item(to_path, at))
}

/// Move row `from` of panel `from_alias` to panel `to_alias`: before
/// row `to` (`Part::Row`), as the last row above the slideout line
/// (`Part::Slideout`), else at the end. The slideout line moves with the
/// rows, so a row put before a slideout row is in the slideout.
pub fn move_row(
    user: &mut CuiFile,
    resolved: &CuiFile,
    from_alias: &str,
    from: &[usize],
    to_alias: &str,
    to: &Part,
) -> Result<Part, EditError> {
    let same = from_alias.eq_ignore_ascii_case(to_alias);
    if same {
        if let Part::Row(to_path) = to {
            // Not into itself, and not onto its own place.
            if to_path.starts_with(from) {
                return Err(EditError::Missing);
            }
        }
    }
    let row = {
        let panel = own_panel(user, resolved, from_alias)?;
        let (rows, index) = rows_of_mut(&mut panel.rows, from).ok_or(EditError::Missing)?;
        if index >= rows.len() {
            return Err(EditError::Missing);
        }
        let row = rows.remove(index);
        if from.len() == 1 {
            row_removed(panel, index);
        }
        row
    };
    // A place after the moved row in its own rows moved one up.
    let to = match to {
        Part::Row(path) if same => {
            let mut path = path.clone();
            let depth = from.len() - 1;
            if path.len() > depth && path[..depth] == from[..depth] && path[depth] > from[depth] {
                path[depth] -= 1;
            }
            Part::Row(path)
        }
        other => other.clone(),
    };
    let panel = own_panel(user, resolved, to_alias)?;
    let path = match &to {
        Part::Row(path) => {
            let (rows, index) = rows_of_mut(&mut panel.rows, path).ok_or(EditError::Missing)?;
            let index = index.min(rows.len());
            rows.insert(index, row);
            if path.len() == 1 {
                row_added(panel, index);
            }
            let mut path = path.clone();
            if let Some(last) = path.last_mut() {
                *last = index;
            }
            path
        }
        Part::Slideout if panel.slideout_from.is_some() => {
            let line = panel.slideout_from.unwrap_or_default();
            panel.rows.insert(line, row);
            panel.slideout_from = Some(line + 1);
            vec![line]
        }
        _ => {
            panel.rows.push(row);
            vec![panel.rows.len() - 1]
        }
    };
    Ok(Part::Row(path))
}

/// Change item `index` of row `path` of panel `alias`.
pub fn set_item(
    user: &mut CuiFile,
    resolved: &CuiFile,
    alias: &str,
    path: &[usize],
    index: usize,
    change: impl FnOnce(&mut PanelItem),
) -> Result<(), EditError> {
    let panel = own_panel(user, resolved, alias)?;
    let item = row_at_mut(&mut panel.rows, path)
        .and_then(|row| row.items.get_mut(index))
        .ok_or(EditError::Missing)?;
    change(item);
    Ok(())
}

/// Add `command` to the My Tools tab, or take it off every panel of the
/// user's when one has it: whether it is there now. It goes into the last
/// row of the tab's last panel, made when there is none, as a small button
/// with its name.
pub fn toggle_my_tools(
    user: &mut CuiFile,
    resolved: &CuiFile,
    command: &str,
    panel_title: &str,
) -> Result<bool, EditError> {
    let command = command.trim();
    let same = |item: &PanelItem| match item {
        PanelItem::Button { tool, .. } => super::command::same_macro(&tool.command, command),
        _ => false,
    };
    let make = |resolved: &CuiFile, alias: &str| {
        let mut item = new_button(resolved, alias, "", command);
        if let PanelItem::Button { style, .. } = &mut item {
            *style = ButtonStyle::SmallWithText;
        }
        item
    };
    toggle_on_my_tools(user, resolved, panel_title, &same, &make)
}

/// Add list `kind` to the My Tools tab, or take it off every panel of the
/// user's when one has it: whether it is there now.
pub fn toggle_my_tools_control(
    user: &mut CuiFile,
    resolved: &CuiFile,
    kind: super::ControlKind,
    panel_title: &str,
) -> Result<bool, EditError> {
    let same =
        |item: &PanelItem| matches!(item, PanelItem::Control { kind: held, .. } if *held == kind);
    let make = |_: &CuiFile, _: &str| PanelItem::control(kind);
    toggle_on_my_tools(user, resolved, panel_title, &same, &make)
}

/// Take what `same` finds off the panels of My Tools, or when none holds
/// it, put `make`'s item in the last row of the tab's last panel (made when
/// there is none): whether it is there now.
fn toggle_on_my_tools(
    user: &mut CuiFile,
    resolved: &CuiFile,
    panel_title: &str,
    same: &dyn Fn(&PanelItem) -> bool,
    make: &dyn Fn(&CuiFile, &str) -> PanelItem,
) -> Result<bool, EditError> {
    fn strip(rows: &mut [PanelRow], same: &dyn Fn(&PanelItem) -> bool) {
        for row in rows.iter_mut() {
            row.items.retain(|item| !same(item));
            for item in row.items.iter_mut() {
                if let PanelItem::SubPanel(rows) = item {
                    strip(rows, same);
                }
            }
        }
    }
    // Only the panels of My Tools: the shipped tabs hold the command too.
    let mine: Vec<String> = resolved
        .ribbon_tab(MY_TOOLS)
        .map(|tab| tab.panels.clone())
        .unwrap_or_default();
    let holding: Vec<String> = resolved
        .ribbon_panels
        .iter()
        .filter(|p| mine.iter().any(|a| a.eq_ignore_ascii_case(&p.alias)))
        .filter(|p| items_deep(&p.rows).any(same))
        .map(|p| p.alias.clone())
        .collect();
    if !holding.is_empty() {
        for alias in holding {
            strip(&mut own_panel(user, resolved, &alias)?.rows, same);
        }
        return Ok(false);
    }
    let last = resolved
        .ribbon_tab(MY_TOOLS)
        .and_then(|tab| {
            tab.panels
                .iter()
                .rev()
                .find(|p| resolved.ribbon_panel(p).is_some())
        })
        .cloned();
    let alias = match last {
        Some(alias) => alias,
        None => {
            let alias = new_panel(user, resolved, panel_title);
            tab_add_panel(user, resolved, MY_TOOLS, &alias, None)?;
            alias
        }
    };
    let item = make(resolved, &alias);
    // The user's file now has the panel: insert on the copy there.
    let resolved_now = {
        let mut merged = resolved.clone();
        for panel in &user.ribbon_panels {
            match merged
                .ribbon_panels
                .iter_mut()
                .find(|p| p.alias.eq_ignore_ascii_case(&panel.alias))
            {
                Some(known) => *known = panel.clone(),
                None => merged.ribbon_panels.push(panel.clone()),
            }
        }
        merged
    };
    let panel = own_panel(user, &resolved_now, &alias)?;
    let (path, at) = last_row(panel);
    if let Some(row) = row_at_mut(&mut panel.rows, &path) {
        row.items.insert(at.min(row.items.len()), item);
    }
    Ok(true)
}

/// The user's copy of the tabs shown while `rule` holds, made from what is
/// in effect: the user's rule stands for the whole rule.
pub(super) fn own_rule<'u>(
    user: &'u mut CuiFile,
    resolved: &CuiFile,
    rule: &ContextRule,
) -> &'u mut TabRule {
    let at = match user.tab_rules.iter().position(|r| r.rule == *rule) {
        Some(at) => at,
        None => {
            user.tab_rules
                .push(resolved.tab_rule(rule).cloned().unwrap_or(TabRule {
                    rule: rule.clone(),
                    tabs: Vec::new(),
                }));
            user.tab_rules.len() - 1
        }
    };
    &mut user.tab_rules[at]
}

/// Tab `tab` also shows while `rule` holds, last. Answers its place.
pub fn add_tab_to_rule(
    user: &mut CuiFile,
    resolved: &CuiFile,
    rule: &ContextRule,
    tab: &str,
) -> Result<usize, EditError> {
    if resolved.ribbon_tab(tab).is_none() {
        return Err(EditError::Missing);
    }
    let own = own_rule(user, resolved, rule);
    if let Some(at) = own.tabs.iter().position(|t| t.eq_ignore_ascii_case(tab)) {
        return Ok(at);
    }
    own.tabs.push(tab.to_string());
    Ok(own.tabs.len() - 1)
}

/// The `index`th tab of `rule` no longer shows for it.
pub fn remove_tab_from_rule(
    user: &mut CuiFile,
    resolved: &CuiFile,
    rule: &ContextRule,
    index: usize,
) -> Result<(), EditError> {
    let own = own_rule(user, resolved, rule);
    if index >= own.tabs.len() {
        return Err(EditError::Missing);
    }
    own.tabs.remove(index);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::cui::merge::Cui;
    use crate::ui::cui::{main_cui, ControlKind};

    fn cui() -> Cui {
        Cui::new(main_cui().clone(), Vec::new(), CuiFile::default())
    }

    /// Run `edit` on a copy of `cui`'s user file and put it back.
    fn edit<T>(cui: &mut Cui, edit: impl FnOnce(&mut CuiFile, &CuiFile) -> T) -> T {
        let mut user = cui.user().clone();
        let resolved = cui.resolved().clone();
        let out = edit(&mut user, &resolved);
        cui.set_user(user);
        out
    }

    fn button(command: &str) -> PanelItem {
        PanelItem::Button {
            tool: Tool {
                command: command.into(),
                ..Tool::default()
            },
            style: ButtonStyle::SmallWithText,
        }
    }

    #[test]
    fn deleting_a_panel_takes_it_off_every_tab_my_tools_too() {
        let mut cui = cui();
        let alias = edit(&mut cui, |user, resolved| new_panel(user, resolved, "P"));
        let tab = edit(&mut cui, |user, resolved| new_tab(user, resolved, "T"));
        for on in [tab.as_str(), MY_TOOLS] {
            edit(&mut cui, |user, resolved| {
                tab_add_panel(user, resolved, on, &alias, None).expect("added")
            });
        }
        let main = main_cui().clone();
        edit(&mut cui, |user, resolved| {
            delete_panel(user, resolved, &[&main], &alias).expect("deleted")
        });
        assert!(cui.resolved().ribbon_panel(&alias).is_none());
        for on in [tab.as_str(), MY_TOOLS] {
            assert!(cui
                .resolved()
                .ribbon_tab(on)
                .expect("tab")
                .panels
                .is_empty());
        }
        assert_eq!(
            edit(&mut cui, |user, _| delete_tab(user, &[&main], MY_TOOLS)),
            Err(EditError::Shipped)
        );
    }

    #[test]
    fn items_go_after_the_picked_one_into_sub_panels_and_move_by_drag() {
        let mut cui = cui();
        let alias = edit(&mut cui, |user, resolved| new_panel(user, resolved, "P"));
        let first = edit(&mut cui, |user, resolved| {
            insert_item(user, resolved, &alias, None, button("LINE")).expect("in")
        });
        assert_eq!(first, Part::Item(vec![0], 0));
        let sub = edit(&mut cui, |user, resolved| {
            insert_item(
                user,
                resolved,
                &alias,
                Some(&first),
                PanelItem::sub(vec![PanelRow::default()]),
            )
            .expect("in")
        });
        assert_eq!(sub, Part::Item(vec![0], 1));
        // Into the sub-panel's first row.
        let inner = edit(&mut cui, |user, resolved| {
            insert_item(
                user,
                resolved,
                &alias,
                Some(&Part::Row(vec![0, 1, 0])),
                button("ARC"),
            )
            .expect("in")
        });
        // A control after LINE, then dragged onto ARC's place.
        let control = edit(&mut cui, |user, resolved| {
            insert_item(
                user,
                resolved,
                &alias,
                Some(&first),
                PanelItem::control(ControlKind::Layer),
            )
            .expect("in")
        });
        // The sub-panel is third now.
        assert_eq!(inner, Part::Item(vec![0, 1, 0], 0));
        let target = Part::Item(vec![0, 2, 0], 0);
        let moved = edit(&mut cui, |user, resolved| {
            move_item_to(user, resolved, &alias, &control, &target).expect("moved")
        });
        // The sub-panel moved one place left when the control left.
        assert_eq!(moved, Part::Item(vec![0, 1, 0], 0));
        let panel = cui.resolved().ribbon_panel(&alias).expect("panel");
        let row = row_at(&panel.rows, &[0, 1, 0]).expect("sub row");
        assert_eq!(row.items.len(), 2);
        assert!(matches!(
            row.items[0],
            PanelItem::Control {
                kind: ControlKind::Layer,
                ..
            }
        ));
        // A sub-panel cannot go into itself.
        assert!(edit(&mut cui, |user, resolved| {
            move_item_to(
                user,
                resolved,
                &alias,
                &Part::Item(vec![0], 1),
                &Part::Row(vec![0, 1, 0]),
            )
        })
        .is_err());
    }

    /// A dragged row goes before the row it is dropped on, in its own
    /// panel or another, and the slideout line moves with the rows.
    #[test]
    fn a_row_is_dragged_to_another_place() {
        let mut cui = cui();
        let row = |title: &str| PanelRow {
            title: title.into(),
            items: Vec::new(),
        };
        let titles = |cui: &Cui, alias: &str| -> (Vec<String>, Option<usize>) {
            let panel = cui.resolved().ribbon_panel(alias).expect("panel");
            (
                panel.rows.iter().map(|r| r.title.clone()).collect(),
                panel.slideout_from,
            )
        };
        let p = edit(&mut cui, |user, resolved| new_panel(user, resolved, "P"));
        let q = edit(&mut cui, |user, resolved| new_panel(user, resolved, "Q"));
        for (alias, rows) in [(&p, ["a", "b", "c"]), (&q, ["x", "y", "z"])] {
            edit(&mut cui, |user, resolved| {
                set_panel(user, resolved, alias, |panel| {
                    panel.rows = rows.iter().map(|t| row(t)).collect();
                    panel.slideout_from = Some(2);
                })
            })
            .expect("set");
        }
        // "c", in the slideout, up before "a": out of the slideout.
        let at = edit(&mut cui, |user, resolved| {
            move_row(user, resolved, &p, &[2], &p, &Part::Row(vec![0]))
        })
        .expect("moved");
        assert_eq!(at, Part::Row(vec![0]));
        assert_eq!(
            titles(&cui, &p),
            (vec!["c".into(), "a".into(), "b".into()], Some(3))
        );
        // "c" down before "b": the place after it moved one up.
        edit(&mut cui, |user, resolved| {
            move_row(user, resolved, &p, &[0], &p, &Part::Row(vec![2]))
        })
        .expect("moved");
        assert_eq!(
            titles(&cui, &p),
            (vec!["a".into(), "c".into(), "b".into()], Some(3))
        );
        // Onto the slideout line: the last row above it.
        edit(&mut cui, |user, resolved| {
            move_row(user, resolved, &p, &[0], &p, &Part::Slideout)
        })
        .expect("moved");
        assert_eq!(
            titles(&cui, &p),
            (vec!["c".into(), "b".into(), "a".into()], Some(3))
        );
        // To another panel, before its slideout row "z": into its slideout.
        edit(&mut cui, |user, resolved| {
            move_row(user, resolved, &p, &[1], &q, &Part::Row(vec![2]))
        })
        .expect("moved");
        assert_eq!(titles(&cui, &p), (vec!["c".into(), "a".into()], Some(2)));
        assert_eq!(
            titles(&cui, &q),
            (
                vec!["x".into(), "y".into(), "b".into(), "z".into()],
                Some(2)
            )
        );
        // On a panel: at its end.
        edit(&mut cui, |user, resolved| {
            move_row(user, resolved, &q, &[0], &p, &Part::Launcher)
        })
        .expect("moved");
        assert_eq!(titles(&cui, &p).0, ["c", "a", "x"]);
        // Not onto itself.
        assert!(edit(&mut cui, |user, resolved| {
            move_row(user, resolved, &p, &[0], &p, &Part::Row(vec![0]))
        })
        .is_err());
        // Was `rows_move_into_and_out_of_the_slideout`.
        {
            let mut cui = self::cui();
            let alias = edit(&mut cui, |user, resolved| new_panel(user, resolved, "P"));
            let second = edit(&mut cui, |user, resolved| {
                new_row(user, resolved, &alias, Some(&Part::Row(vec![0]))).expect("row")
            });
            assert_eq!(second, Part::Row(vec![1]));
            assert_eq!(
                cui.resolved().ribbon_panel(&alias).map(|p| p.slideout_from),
                Some(Some(2))
            );
            // Down over the line: into the slideout.
            edit(&mut cui, |user, resolved| {
                move_part(user, resolved, &alias, &second, false)
            })
            .expect("moved");
            let panel = cui.resolved().ribbon_panel(&alias).expect("panel").clone();
            assert_eq!(panel.slideout_from, Some(1));
            assert_eq!(panel.slideout_rows().len(), 1);
            // And back up.
            edit(&mut cui, |user, resolved| {
                move_part(user, resolved, &alias, &second, true)
            })
            .expect("moved");
            assert_eq!(
                cui.resolved().ribbon_panel(&alias).map(|p| p.slideout_from),
                Some(Some(2))
            );
            // Deleting a row before the line keeps the line under the rest.
            edit(&mut cui, |user, resolved| {
                delete_part(user, resolved, &alias, &Part::Row(vec![0]))
            })
            .expect("deleted");
            assert_eq!(
                cui.resolved().ribbon_panel(&alias).map(|p| p.slideout_from),
                Some(Some(1))
            );
        }
    }

    #[test]
    fn my_tools_gets_a_panel_then_takes_the_command_off_again() {
        let mut cui = cui();
        let added = edit(&mut cui, |user, resolved| {
            toggle_my_tools(user, resolved, "CIRCLE", "Panel 1").expect("toggled")
        });
        assert!(added);
        let tab = cui.resolved().ribbon_tab(MY_TOOLS).expect("tab").clone();
        assert_eq!(tab.panels.len(), 1);
        let panel = cui
            .resolved()
            .ribbon_panel(&tab.panels[0])
            .expect("panel")
            .clone();
        assert_eq!(panel.tools().len(), 1);
        let added = edit(&mut cui, |user, resolved| {
            toggle_my_tools(user, resolved, "line", "Panel 1").expect("toggled")
        });
        assert!(added);
        let removed = edit(&mut cui, |user, resolved| {
            toggle_my_tools(user, resolved, "circle", "Panel 1").expect("toggled")
        });
        assert!(!removed);
        let panel = cui
            .resolved()
            .ribbon_panel(&tab.panels[0])
            .expect("panel")
            .clone();
        assert_eq!(panel.tools().len(), 1);
        assert!(crate::ui::cui::command::same_macro(
            &panel.tools()[0].command,
            "line"
        ));
        // A list goes on and comes off the same way.
        let kind = crate::ui::cui::ControlKind::DimStyle;
        let added = edit(&mut cui, |user, resolved| {
            toggle_my_tools_control(user, resolved, kind, "Panel 1").expect("toggled")
        });
        assert!(added);
        let lists = |cui: &Cui| {
            let panel = cui.resolved().ribbon_panel(&tab.panels[0]).expect("panel");
            panel
                .rows
                .iter()
                .flat_map(|row| &row.items)
                .filter(
                    |item| matches!(item, PanelItem::Control { kind: held, .. } if held == &kind),
                )
                .count()
        };
        assert_eq!(lists(&cui), 1);
        let removed = edit(&mut cui, |user, resolved| {
            toggle_my_tools_control(user, resolved, kind, "Panel 1").expect("toggled")
        });
        assert!(!removed);
        assert_eq!(lists(&cui), 0);
    }

    #[test]
    fn a_copied_panel_gets_its_own_alias_and_tool_ids() {
        let mut cui = cui();
        let alias = edit(&mut cui, |user, resolved| new_panel(user, resolved, "P"));
        edit(&mut cui, |user, resolved| {
            insert_item(
                user,
                resolved,
                &alias,
                None,
                new_button(resolved, &alias, "", "LINE"),
            )
            .expect("in")
        });
        let panel = cui.resolved().ribbon_panel(&alias).expect("panel").clone();
        let copy = edit(&mut cui, |user, resolved| {
            add_panel_copy(user, resolved, &panel)
        });
        assert_ne!(copy, alias);
        let copied = cui.resolved().ribbon_panel(&copy).expect("copy");
        assert_ne!(copied.tools()[0].id, panel.tools()[0].id);
    }

    /// A split button's list is edited entry by entry: a tool after another,
    /// a separator, moved by drag and up, deleted.
    #[test]
    fn a_split_buttons_list_is_edited_entry_by_entry() {
        use crate::ui::cui::ribbon::{SplitDef, SplitEntry};
        let mut cui = cui();
        let alias = edit(&mut cui, |user, resolved| new_panel(user, resolved, "P"));
        let split = PanelItem::Split(SplitDef {
            id: "s".into(),
            title: "Circle".into(),
            ..SplitDef::default()
        });
        let Part::Item(path, index) = edit(&mut cui, |user, resolved| {
            insert_item(user, resolved, &alias, None, split).expect("in")
        }) else {
            panic!("an item");
        };
        let tool = |command: &str| {
            SplitEntry::Tool(Box::new(Tool {
                command: command.into(),
                ..Tool::default()
            }))
        };
        for command in ["A", "B"] {
            edit(&mut cui, |user, resolved| {
                insert_entry(user, resolved, &alias, &path, index, None, tool(command)).expect("in")
            });
        }
        edit(&mut cui, |user, resolved| {
            insert_entry(
                user,
                resolved,
                &alias,
                &path,
                index,
                Some(0),
                SplitEntry::Separator,
            )
        })
        .expect("separator");
        edit(&mut cui, |user, resolved| {
            insert_entry(user, resolved, &alias, &path, index, Some(0), tool("C"))
        })
        .expect("after A");
        let commands = |cui: &Cui| -> Vec<String> {
            match &cui.resolved().ribbon_panel(&alias).expect("panel").rows[0].items[index] {
                PanelItem::Split(split) => split
                    .entries()
                    .iter()
                    .map(|entry| match entry {
                        SplitEntry::Tool(tool) => tool.command.clone(),
                        SplitEntry::Separator => "|".into(),
                    })
                    .collect(),
                _ => Vec::new(),
            }
        };
        assert_eq!(commands(&cui), ["A", "C", "|", "B"]);
        // B dragged onto A's place, then the separator up, then deleted.
        edit(&mut cui, |user, resolved| {
            move_entry_to(user, resolved, &alias, &path, index, 3, 0)
        })
        .expect("moved");
        assert_eq!(commands(&cui), ["B", "A", "C", "|"]);
        edit(&mut cui, |user, resolved| {
            move_part(
                user,
                resolved,
                &alias,
                &Part::Entry(path.clone(), index, 3),
                true,
            )
        })
        .expect("up");
        assert_eq!(commands(&cui), ["B", "A", "|", "C"]);
        edit(&mut cui, |user, resolved| {
            delete_part(user, resolved, &alias, &Part::Entry(path.clone(), index, 2))
        })
        .expect("deleted");
        assert_eq!(commands(&cui), ["B", "A", "C"]);
    }

    /// A tab put on a state shows for it; taken off, it no longer does;
    /// Revert brings back the state as it comes with OCS.
    #[test]
    fn a_tab_goes_on_a_state_and_off_again() {
        use crate::ui::cui::changes;
        use crate::ui::cui::ribbon::ContextRule;
        let mut cui = cui();
        let rule = ContextRule::BlockEdit;
        let shipped = cui.resolved().tab_rule(&rule).expect("rule").clone();
        let at = edit(&mut cui, |user, resolved| {
            add_tab_to_rule(user, resolved, &rule, "rtDraw").expect("added")
        });
        assert_eq!(at, shipped.tabs.len());
        let tabs = |cui: &Cui| cui.resolved().tab_rule(&rule).expect("rule").tabs.clone();
        assert_eq!(tabs(&cui).last().map(String::as_str), Some("rtDraw"));
        // Twice: still once.
        edit(&mut cui, |user, resolved| {
            add_tab_to_rule(user, resolved, &rule, "rtDraw").expect("added")
        });
        assert_eq!(tabs(&cui).len(), shipped.tabs.len() + 1);
        assert!(edit(&mut cui, |user, resolved| {
            add_tab_to_rule(user, resolved, &rule, "rtNone")
        })
        .is_err());
        assert!(changes::changes(&cui)
            .iter()
            .any(|c| c.part == changes::Part::TabRule("OnBlockEdit".into())));
        edit(&mut cui, |user, resolved| {
            remove_tab_from_rule(user, resolved, &rule, 0).expect("removed")
        });
        assert_eq!(tabs(&cui), vec!["rtDraw".to_string()]);
        let below = cui.below_user().clone();
        edit(&mut cui, |user, _| {
            changes::revert(user, &below, &changes::Part::TabRule("OnBlockEdit".into()))
        });
        assert_eq!(tabs(&cui), shipped.tabs);
    }
}
