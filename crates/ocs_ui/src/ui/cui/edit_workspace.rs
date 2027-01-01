//! Edits of the Workspaces page: the switch list (workspaces and
//! separators), and each workspace's menus, toolbars, ribbon tabs and On
//! Switch commands. Every edit goes to the user's file; a workspace of the
//! main file that changes is copied there first.

use super::command::{self, CommandDef};
use super::edit::{edit_workspace, unique, EditError};
use super::workspace::{new_workspace_id, PanelState, WsListEntry, WsPanel, WsRef, WsStack};
use super::{CuiFile, Tool, Tristate, Workspace, WorkspaceToolbar};

/// A list inside a workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WsList {
    Menus,
    Toolbars,
    Panels,
    Ribbon,
    OnSwitch,
}

impl WsList {
    pub const ALL: [WsList; 5] = [
        WsList::Menus,
        WsList::Toolbars,
        WsList::Panels,
        WsList::Ribbon,
        WsList::OnSwitch,
    ];
}

/// Where a palette of a workspace is, as the Workspaces page lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaletteSide {
    Left,
    Right,
    Floating,
    /// Left as it is, or at a place OCS has no dock for (top, bottom).
    Unplaced,
}

impl PaletteSide {
    pub const ALL: [PaletteSide; 4] = [
        PaletteSide::Left,
        PaletteSide::Right,
        PaletteSide::Floating,
        PaletteSide::Unplaced,
    ];

    pub fn of(panel: &WsPanel) -> PaletteSide {
        match panel.state {
            Some(PanelState::Left) => PaletteSide::Left,
            Some(PanelState::Right) => PaletteSide::Right,
            Some(PanelState::Floating) => PaletteSide::Floating,
            _ => PaletteSide::Unplaced,
        }
    }

    /// The side's stack (`LDOCK`, `RDOCK`); none for the others.
    pub fn stack(self) -> Option<&'static str> {
        match self {
            PaletteSide::Left => Some(super::palette_layout::LEFT_STACK),
            PaletteSide::Right => Some(super::palette_layout::RIGHT_STACK),
            _ => None,
        }
    }
}

/// The groups of the docked side palette `id` is on in `workspace`, and
/// that side; `None` when it is not docked.
fn side_groups(
    workspace: &Workspace,
    id: &str,
) -> Option<(PaletteSide, Vec<super::palette_layout::PaletteGroup>)> {
    let side = PaletteSide::of(
        workspace
            .panels
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(id))?,
    );
    side.stack()?;
    let panels: Vec<&WsPanel> = workspace
        .panels
        .iter()
        .filter(|p| PaletteSide::of(p) == side)
        .collect();
    let (groups, _) = super::palette_layout::read_side(&panels, None);
    Some((side, groups))
}

/// Docked palette `id`'s group and its place in it (both from 0).
pub fn palette_place(workspace: &Workspace, id: &str) -> Option<(u32, u32)> {
    let (_, groups) = side_groups(workspace, id)?;
    groups.iter().enumerate().find_map(|(group, g)| {
        let row = g
            .panels
            .iter()
            .position(|(p, _)| p.eq_ignore_ascii_case(id))?;
        Some((group as u32, row as u32))
    })
}

/// Move docked palette `id` into group `group` at place `place` (both from
/// 0) of its side; the side's other palettes shift. A group past the last
/// makes a new one at the end, a place past the bottom is the bottom.
pub fn move_palette(workspace: &mut Workspace, id: &str, group: u32, place: u32) {
    let Some((side, mut groups)) = side_groups(workspace, id) else {
        return;
    };
    let mut moving = None;
    for g in &mut groups {
        if let Some(at) = g
            .panels
            .iter()
            .position(|(p, _)| p.eq_ignore_ascii_case(id))
        {
            moving = Some(g.panels.remove(at));
        }
    }
    let Some(moving) = moving else {
        return;
    };
    let group = group as usize;
    // Counted before the move: a group the palette left empty is not gone
    // yet.
    match groups.get_mut(group) {
        Some(g) => {
            let at = (place as usize).min(g.panels.len());
            g.panels.insert(at, moving);
        }
        None => groups.push(super::palette_layout::PaletteGroup {
            panels: vec![moving],
            width: None,
        }),
    }
    groups.retain(|g| !g.panels.is_empty());
    let stack = side.stack().unwrap_or_default();
    for (pid, pos) in super::palette_layout::write_side(&groups) {
        if let Some(panel) = workspace
            .panels
            .iter_mut()
            .find(|p| p.id.eq_ignore_ascii_case(&pid))
        {
            panel.stack = stack.to_string();
            panel.order = Some(pos.order);
            panel.group = Some(pos.group);
            panel.dock_y = Some(pos.row as f32);
            panel.dock_height = pos.height;
            panel.dock_width = pos.width;
        }
    }
}

/// Workspace `workspace`'s settings of stack `id`, a new entry when it has
/// none.
pub fn stack_mut<'a>(workspace: &'a mut Workspace, id: &str) -> &'a mut WsStack {
    let at = match workspace
        .stacks
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(id))
    {
        Some(at) => at,
        None => {
            workspace.stacks.push(WsStack {
                id: id.to_string(),
                ..WsStack::default()
            });
            workspace.stacks.len() - 1
        }
    };
    &mut workspace.stacks[at]
}

/// Change the switch list with `change`; the user's file gets the list in
/// effect first.
pub(super) fn edit_list<T>(
    user: &mut CuiFile,
    resolved: &CuiFile,
    change: impl FnOnce(&mut Vec<WsListEntry>) -> Result<T, EditError>,
) -> Result<T, EditError> {
    // As it is in effect, with the workspaces that came since it was
    // written; it then knows of every workspace there is.
    let mut list = resolved.switch_list();
    let out = change(&mut list)?;
    user.workspace_list = Some(list);
    // Those it knew of before stay known: a workspace deleted earlier is
    // not in effect any more, and must not come back.
    for id in resolved.workspaces.iter().map(|w| w.uid().to_string()) {
        if !user
            .workspace_known
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&id))
        {
            user.workspace_known.push(id);
        }
    }
    Ok(out)
}

/// Whether a workspace of `file` has the ID `id`.
fn has_id(file: &CuiFile, id: &str) -> bool {
    file.workspaces
        .iter()
        .any(|w| w.uid().eq_ignore_ascii_case(id))
}

/// A name no workspace has yet, from `base`.
pub fn free_name(resolved: &CuiFile, base: &str) -> String {
    unique(base.trim(), |name| resolved.workspace(name).is_some())
}

/// A new workspace called `name`: the default workspace's menus, toolbars
/// and ribbon tabs (all of them when it lists none), `panels` left as they
/// are, and nothing run on a switch.
pub fn new_workspace(resolved: &CuiFile, name: &str, panels: Vec<WsPanel>) -> Workspace {
    let id = new_workspace_id(name, |id| has_id(resolved, id));
    let base = resolved.default_workspace();
    let menus = match base.and_then(|w| w.menus.clone()) {
        Some(menus) => menus,
        None => resolved
            .menus
            .iter()
            .map(|m| WsRef::new(m.alias.clone()))
            .collect(),
    };
    Workspace {
        menus: Some(menus),
        toolbars: base.map(|w| w.toolbars.clone()).unwrap_or_default(),
        ribbon_tabs: base.and_then(|w| w.ribbon_tabs.clone()),
        panels,
        ..Workspace::named(name.trim(), id)
    }
}

/// Put `workspace` in the switch list at `at` (the end when `None`). Its
/// index in the list.
pub fn add_workspace(
    user: &mut CuiFile,
    resolved: &CuiFile,
    workspace: Workspace,
    at: Option<usize>,
) -> Result<usize, EditError> {
    if !super::edit::valid_title(&workspace.name) {
        return Err(EditError::BadTitle);
    }
    if resolved.workspace(&workspace.name).is_some() {
        return Err(EditError::NameTaken);
    }
    let name = workspace.name.clone();
    let index = edit_list(user, resolved, |list| {
        let at = at.unwrap_or(list.len()).min(list.len());
        list.insert(at, WsListEntry::workspace(name));
        Ok(at)
    })?;
    let mut workspace = workspace;
    super::edit::stamp_known(&mut workspace, resolved);
    user.workspaces.push(workspace);
    Ok(index)
}

/// A copy of workspace `name` (named `"<name> copy"`), at `at`.
pub fn copy_workspace(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    at: Option<usize>,
) -> Result<usize, EditError> {
    let from = resolved.workspace(name).ok_or(EditError::Missing)?;
    let title = free_name(resolved, &super::duplicate::copy_name(&from.name));
    let id = new_workspace_id(&title, |id| has_id(resolved, id));
    let copy = Workspace {
        name: title,
        id,
        default: false,
        ..from.clone()
    };
    add_workspace(user, resolved, copy, at)
}

/// A separator at `at` (the end when `None`). Its index.
pub fn add_separator(
    user: &mut CuiFile,
    resolved: &CuiFile,
    at: Option<usize>,
) -> Result<usize, EditError> {
    edit_list(user, resolved, |list| {
        let at = at.unwrap_or(list.len()).min(list.len());
        list.insert(at, WsListEntry::separator());
        Ok(at)
    })
}

/// Take entry `index` out of the switch list; a workspace goes from the
/// file too. The last workspace stays. The removed workspace's name.
pub fn remove_entry(
    user: &mut CuiFile,
    resolved: &CuiFile,
    index: usize,
) -> Result<Option<String>, EditError> {
    let list = resolved.switch_list();
    let entry = list.get(index).ok_or(EditError::Missing)?;
    if !entry.is_separator() && resolved.workspaces.len() <= 1 {
        return Err(EditError::LastWorkspace);
    }
    let removed = (!entry.is_separator()).then(|| entry.name.clone());
    edit_list(user, resolved, |list| {
        if index < list.len() {
            list.remove(index);
        }
        Ok(())
    })?;
    if let Some(name) = &removed {
        user.workspaces
            .retain(|w| !w.name.eq_ignore_ascii_case(name));
    }
    Ok(removed)
}

/// Whether entry `index` can be removed: a separator always, a workspace
/// unless it is the last one.
pub fn can_remove(resolved: &CuiFile, index: usize) -> bool {
    match resolved.switch_list().get(index) {
        Some(entry) if entry.is_separator() => true,
        Some(_) => resolved.workspaces.len() > 1,
        None => false,
    }
}

/// Move switch-list entry `from` to `to`. Its new index.
pub fn move_entry(
    user: &mut CuiFile,
    resolved: &CuiFile,
    from: usize,
    to: usize,
) -> Result<usize, EditError> {
    edit_list(user, resolved, |list| {
        if from >= list.len() {
            return Err(EditError::Missing);
        }
        let entry = list.remove(from);
        let to = to.min(list.len());
        list.insert(to, entry);
        Ok(to)
    })
}

/// Show or hide switch-list entry `index` in the switch lists.
pub fn set_entry_display(
    user: &mut CuiFile,
    resolved: &CuiFile,
    index: usize,
    display: bool,
) -> Result<(), EditError> {
    edit_list(user, resolved, |list| {
        let entry = list.get_mut(index).ok_or(EditError::Missing)?;
        entry.display = display;
        Ok(())
    })
}

/// Give workspace `name` the name `to`; its ID and place stay. The new
/// name.
pub fn rename_workspace(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    to: &str,
) -> Result<String, EditError> {
    let to = to.trim().to_string();
    if !super::edit::valid_title(&to) {
        return Err(EditError::BadTitle);
    }
    if !to.eq_ignore_ascii_case(name) && resolved.workspace(&to).is_some() {
        return Err(EditError::NameTaken);
    }
    let new = to.clone();
    edit_list(user, resolved, |list| {
        for entry in list.iter_mut() {
            if entry.name.eq_ignore_ascii_case(name) {
                entry.name = new.clone();
            }
        }
        Ok(())
    })?;
    edit_workspace(user, resolved, name, |w| w.name = to.clone())?;
    Ok(to)
}

/// Make workspace `name` the default one (`on`), or not. Only one is.
pub fn set_default(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    on: bool,
) -> Result<(), EditError> {
    if on {
        for other in resolved
            .workspaces
            .iter()
            .filter(|w| w.default && !w.name.eq_ignore_ascii_case(name))
        {
            edit_workspace(user, resolved, &other.name, |w| w.default = false)?;
        }
    }
    edit_workspace(user, resolved, name, |w| w.default = on)
}

/// The length of list `which` of `workspace` as shown (a menu list of
/// `None` shows every menu).
pub fn list_len(resolved: &CuiFile, workspace: &Workspace, which: WsList) -> usize {
    match which {
        WsList::Menus => workspace
            .menus
            .as_ref()
            .map_or(resolved.menus.len(), Vec::len),
        WsList::Toolbars => workspace.toolbars.len(),
        WsList::Panels => panels_of(workspace).len(),
        WsList::Ribbon => workspace.ribbon_tabs.as_ref().map_or(0, Vec::len),
        WsList::OnSwitch => workspace.on_switch.len(),
    }
}

/// The menus `workspace` lists, made explicit.
pub(super) fn menus_of<'w>(resolved: &CuiFile, workspace: &'w mut Workspace) -> &'w mut Vec<WsRef> {
    workspace.menus.get_or_insert_with(|| {
        resolved
            .menus
            .iter()
            .map(|m| WsRef::new(m.alias.clone()))
            .collect()
    })
}

/// Where a toolbar `alias` starts out when a workspace adds it.
fn toolbar_entry(resolved: &CuiFile, alias: &str) -> WorkspaceToolbar {
    let toolbar = resolved.toolbar(alias);
    WorkspaceToolbar {
        alias: alias.to_string(),
        display: true,
        pos: toolbar.map(|t| t.pos).unwrap_or_default(),
        x: toolbar.map_or(0.0, |t| t.x),
        y: toolbar.map_or(0.0, |t| t.y),
        ..WorkspaceToolbar::default()
    }
}

/// Put `id` (a menu, toolbar, tab or command) into list `which` of
/// workspace `name` at `at` (the end when `None`). Its index.
pub fn insert_ref(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    which: WsList,
    at: Option<usize>,
    id: &str,
) -> Result<usize, EditError> {
    let mut index = 0;
    edit_workspace(user, resolved, name, |w| {
        let place = |len: usize| at.unwrap_or(len).min(len);
        match which {
            WsList::Menus => {
                let menus = menus_of(resolved, w);
                index = place(menus.len());
                menus.insert(index, WsRef::new(id));
            }
            WsList::Toolbars => {
                index = place(w.toolbars.len());
                w.toolbars.insert(index, toolbar_entry(resolved, id));
            }
            WsList::Ribbon => {
                let tabs = w.ribbon_tabs.get_or_insert_with(Vec::new);
                index = place(tabs.len());
                tabs.insert(index, WsRef::new(id));
            }
            WsList::OnSwitch => {
                index = place(w.on_switch.len());
                w.on_switch.insert(index, id.to_string());
            }
            WsList::Panels => {}
        }
    })?;
    Ok(index)
}

/// The ids of list `which` of `workspace`, as the page shows it.
pub fn ref_ids(resolved: &CuiFile, workspace: &Workspace, which: WsList) -> Vec<String> {
    match which {
        WsList::Menus => match &workspace.menus {
            Some(menus) => menus.iter().map(|m| m.id.clone()).collect(),
            None => resolved.menus.iter().map(|m| m.alias.clone()).collect(),
        },
        WsList::Toolbars => workspace.toolbars.iter().map(|t| t.alias.clone()).collect(),
        WsList::Panels => panels_of(workspace).into_iter().map(|p| p.id).collect(),
        WsList::Ribbon => workspace
            .ribbon_tabs
            .iter()
            .flatten()
            .map(|t| t.id.clone())
            .collect(),
        WsList::OnSwitch => workspace.on_switch.clone(),
    }
}

/// Take entry `index` out of list `which` of workspace `name`: only this
/// workspace stops showing it.
pub fn remove_ref(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    which: WsList,
    index: usize,
) -> Result<(), EditError> {
    let mut found = false;
    edit_workspace(user, resolved, name, |w| {
        found = match which {
            WsList::Menus => take(menus_of(resolved, w), index),
            WsList::Toolbars => take(&mut w.toolbars, index),
            WsList::Ribbon => w.ribbon_tabs.as_mut().is_some_and(|t| take(t, index)),
            WsList::OnSwitch => take(&mut w.on_switch, index),
            WsList::Panels => false,
        };
    })?;
    if found {
        Ok(())
    } else {
        Err(EditError::Missing)
    }
}

fn take<T>(list: &mut Vec<T>, index: usize) -> bool {
    let found = index < list.len();
    if found {
        list.remove(index);
    }
    found
}

/// Whether entry `index` of list `which` shows.
pub fn ref_shown(resolved: &CuiFile, workspace: &Workspace, which: WsList, index: usize) -> bool {
    match which {
        WsList::Menus => match &workspace.menus {
            Some(menus) => menus.get(index).is_some_and(|m| m.display),
            None => index < resolved.menus.len(),
        },
        WsList::Toolbars => workspace.toolbars.get(index).is_some_and(|t| t.display),
        WsList::Ribbon => workspace
            .ribbon_tabs
            .as_ref()
            .and_then(|t| t.get(index))
            .is_some_and(|t| t.display),
        WsList::Panels => panels_of(workspace)
            .get(index)
            .is_some_and(|p| p.display != Tristate::Off),
        WsList::OnSwitch => true,
    }
}

/// Show or hide entry `index` of list `which` (Show menu, toolbar, tab,
/// palette). A palette keeps its place, also none.
pub fn set_ref_shown(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    which: WsList,
    index: usize,
    shown: bool,
) -> Result<(), EditError> {
    edit_workspace(user, resolved, name, |w| match which {
        WsList::Menus => {
            if let Some(menu) = menus_of(resolved, w).get_mut(index) {
                menu.display = shown;
            }
        }
        WsList::Toolbars => {
            if let Some(bar) = w.toolbars.get_mut(index) {
                bar.display = shown;
            }
        }
        WsList::Ribbon => {
            if let Some(tab) = w.ribbon_tabs.as_mut().and_then(|t| t.get_mut(index)) {
                tab.display = shown;
            }
        }
        WsList::Panels => {
            if let Some(panel) = panel_mut(w, index) {
                panel.display = if shown { Tristate::On } else { Tristate::Off };
            }
        }
        WsList::OnSwitch => {}
    })
}

/// Point entry `index` of list `which` at `id` instead; its place and
/// display stay.
pub fn set_ref_id(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    which: WsList,
    index: usize,
    id: &str,
) -> Result<(), EditError> {
    edit_workspace(user, resolved, name, |w| match which {
        WsList::Menus => {
            if let Some(menu) = menus_of(resolved, w).get_mut(index) {
                menu.id = id.to_string();
            }
        }
        WsList::Toolbars => {
            if let Some(bar) = w.toolbars.get_mut(index) {
                bar.alias = id.to_string();
            }
        }
        WsList::Ribbon => {
            if let Some(tab) = w.ribbon_tabs.as_mut().and_then(|t| t.get_mut(index)) {
                tab.id = id.to_string();
            }
        }
        WsList::OnSwitch => {
            if let Some(entry) = w.on_switch.get_mut(index) {
                *entry = id.to_string();
            }
        }
        WsList::Panels => {}
    })
}

/// Move entry `from` of list `which` to `to`. Its new index.
pub fn move_ref(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    which: WsList,
    from: usize,
    to: usize,
) -> Result<usize, EditError> {
    fn shift<T>(list: &mut Vec<T>, from: usize, to: usize) -> Option<usize> {
        if from >= list.len() {
            return None;
        }
        let entry = list.remove(from);
        let to = to.min(list.len());
        list.insert(to, entry);
        Some(to)
    }
    let mut at = None;
    edit_workspace(user, resolved, name, |w| {
        at = match which {
            WsList::Menus => shift(menus_of(resolved, w), from, to),
            WsList::Toolbars => shift(&mut w.toolbars, from, to),
            WsList::Ribbon => w.ribbon_tabs.as_mut().and_then(|t| shift(t, from, to)),
            WsList::OnSwitch => shift(&mut w.on_switch, from, to),
            // The panels keep their fixed order.
            WsList::Panels => None,
        };
    })?;
    at.ok_or(EditError::Missing)
}

/// The command that runs `macro_`: one the file has, else a new command
/// of the user's (titled, with help and picture as in `tool`). Its id.
pub fn command_for(user: &mut CuiFile, resolved: &CuiFile, tool: &Tool) -> String {
    let macro_ = tool.command.trim();
    if let Some(known) = resolved
        .commands
        .iter()
        .find(|c| command::same_macro(&c.macro_, macro_))
    {
        let titled = tool.title.trim().is_empty() || tool.title.trim() == known.name;
        if titled && tool.help.trim().is_empty() && tool.small.is_none() {
            return known.id.clone();
        }
    }
    let id = command::id_for(macro_, |id| {
        resolved.command(id).is_some() || user.command(id).is_some()
    });
    user.commands.push(CommandDef::of(tool, id.clone()));
    id
}

/// Every panel OCS has, as a workspace leaves it ("Don't change").
pub fn known_panels() -> Vec<WsPanel> {
    crate::ui::dock::PanelId::ALL
        .into_iter()
        .filter_map(|id| {
            Some(WsPanel {
                id: id.cui_id()?.to_string(),
                title: crate::t!(id.title()).into_owned(),
                ..WsPanel::default()
            })
        })
        .collect()
}

/// The Panels list of `workspace` as the page shows it, in a fixed order:
/// every panel OCS has (the workspace's entry where it has one, else left
/// as it is), then its entries for panels OCS does not have.
pub fn panels_of(workspace: &Workspace) -> Vec<WsPanel> {
    let own = |id: &str| {
        workspace
            .panels
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(id))
            .cloned()
    };
    let known = known_panels();
    let mut out: Vec<WsPanel> = known
        .iter()
        .map(|panel| own(&panel.id).unwrap_or_else(|| panel.clone()))
        .collect();
    out.extend(
        workspace
            .panels
            .iter()
            .filter(|p| !known.iter().any(|k| k.id.eq_ignore_ascii_case(&p.id)))
            .cloned(),
    );
    out
}

/// Put palette `index` of [`panels_of`] on side `side`, after the ones
/// there, shown; `None`: a switch leaves it as it is.
pub fn place_panel(workspace: &mut Workspace, index: usize, side: Option<PaletteSide>) {
    let Some(panel) = panel_mut(workspace, index) else {
        return;
    };
    panel.state = match side {
        Some(PaletteSide::Left) => Some(PanelState::Left),
        Some(PaletteSide::Right) => Some(PanelState::Right),
        Some(PaletteSide::Floating) => Some(PanelState::Floating),
        Some(PaletteSide::Unplaced) | None => None,
    };
    let stack = side.and_then(PaletteSide::stack).unwrap_or_default();
    panel.stack = stack.to_string();
    panel.display = if panel.state.is_some() {
        Tristate::On
    } else {
        Tristate::Keep
    };
    // Its place on the side it came from.
    panel.group = None;
    panel.order = None;
    panel.dock_y = None;
    // The side is written in OCS's own groups: this one the last.
    let id = panel.id.clone();
    if side.and_then(PaletteSide::stack).is_some() {
        move_palette(workspace, &id, u32::MAX, 0);
    }
}

/// Entry `index` of the Panels list of `workspace`, made one of its own
/// entries first when it is one it leaves as it is.
pub fn panel_mut(workspace: &mut Workspace, index: usize) -> Option<&mut WsPanel> {
    let panel = panels_of(workspace).into_iter().nth(index)?;
    let at = match workspace
        .panels
        .iter()
        .position(|p| p.id.eq_ignore_ascii_case(&panel.id))
    {
        Some(at) => at,
        None => {
            workspace.panels.push(panel);
            workspace.panels.len() - 1
        }
    };
    workspace.panels.get_mut(at)
}

#[cfg(test)]
mod tests {
    /// Moving a palette into another group renumbers its side, so no two
    /// palettes share a place.
    #[test]
    fn a_palette_moved_to_another_group_renumbers_the_side() {
        let docked = |id: &str, group: u32| WsPanel {
            id: id.into(),
            state: Some(PanelState::Left),
            stack: "LDOCK".into(),
            group: Some(group),
            ..WsPanel::default()
        };
        let mut w = Workspace::named("W", "wsW");
        w.panels = vec![
            docked("PROPERTIES", 0),
            docked("LAYERS", 1),
            docked("LIBRARY", 1),
        ];
        move_palette(&mut w, "LIBRARY", 0, 0);
        assert_eq!(palette_place(&w, "LIBRARY"), Some((0, 0)));
        assert_eq!(palette_place(&w, "PROPERTIES"), Some((0, 1)));
        assert_eq!(palette_place(&w, "LAYERS"), Some((1, 0)));
        let mut orders: Vec<u32> = w.panels.iter().filter_map(|p| p.order).collect();
        orders.sort_unstable();
        assert_eq!(orders, [0, 1, 2]);
        // A group past the last is a new one at the end.
        move_palette(&mut w, "PROPERTIES", 9, 0);
        assert_eq!(palette_place(&w, "PROPERTIES"), Some((2, 0)));
    }

    use super::*;
    use crate::ui::cui::merge::Cui;
    use crate::ui::cui::workspace::SEPARATOR;
    use crate::ui::cui::Menu;

    fn file() -> CuiFile {
        let ws = |name: &str| Workspace::named(name, name);
        CuiFile {
            menus: ["file", "edit", "view"]
                .iter()
                .map(|alias| Menu {
                    alias: alias.to_string(),
                    title: alias.to_string(),
                    ..Menu::default()
                })
                .collect(),
            workspaces: vec![ws("a"), ws("b")],
            ..CuiFile::default()
        }
    }

    fn resolved(user: &CuiFile) -> CuiFile {
        Cui::new(file(), Vec::new(), user.clone())
            .resolved()
            .clone()
    }

    fn names(file: &CuiFile) -> Vec<String> {
        file.switch_list().into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn a_new_workspace_gets_its_id_and_the_default_menus() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        let ws = new_workspace(&r, "My Space", Vec::new());
        assert_eq!(ws.id, "wsMySpace");
        assert_eq!(ws.menus.as_ref().map(Vec::len), Some(3));
        assert_eq!(add_workspace(&mut user, &r, ws, None), Ok(2));
        let r = resolved(&user);
        assert_eq!(names(&r), ["a", "b", "My Space"]);
        let again = new_workspace(&r, "My Space", Vec::new());
        assert_eq!(
            add_workspace(&mut user, &r, again, None),
            Err(EditError::NameTaken)
        );
    }

    #[test]
    fn separators_and_copies_go_before_the_picked_row() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        add_separator(&mut user, &r, Some(1)).unwrap();
        let r = resolved(&user);
        copy_workspace(&mut user, &r, "a", Some(0)).unwrap();
        let r = resolved(&user);
        assert_eq!(names(&r), ["a copy", "a", SEPARATOR, "b"]);
        assert_ne!(r.workspace("a copy").unwrap().id, "a");
    }

    #[test]
    fn the_last_workspace_stays_and_a_removed_one_is_gone() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        assert_eq!(remove_entry(&mut user, &r, 0), Ok(Some("a".into())));
        let r = resolved(&user);
        assert_eq!(names(&r), ["b"]);
        assert!(r.workspace("a").is_none());
        assert!(!can_remove(&r, 0));
        assert_eq!(
            remove_entry(&mut user, &r, 0),
            Err(EditError::LastWorkspace)
        );
    }

    #[test]
    fn menus_are_appended_inserted_hidden_and_removed() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        assert_eq!(
            insert_ref(&mut user, &r, "a", WsList::Menus, Some(0), "view"),
            Ok(0)
        );
        let r = resolved(&user);
        let ids = |r: &CuiFile| -> Vec<String> {
            r.workspace("a")
                .unwrap()
                .menus
                .clone()
                .unwrap()
                .into_iter()
                .map(|m| m.id)
                .collect()
        };
        assert_eq!(ids(&r), ["view", "file", "edit", "view"]);
        set_ref_shown(&mut user, &r, "a", WsList::Menus, 1, false).unwrap();
        let r = resolved(&user);
        assert_eq!(
            r.workspace("a").unwrap().shown_menus().unwrap(),
            ["view", "edit", "view"]
        );
        remove_ref(&mut user, &r, "a", WsList::Menus, 3).unwrap();
        let r = resolved(&user);
        set_ref_id(&mut user, &r, "a", WsList::Menus, 0, "edit").unwrap();
        let r = resolved(&user);
        assert_eq!(ids(&r), ["edit", "file", "edit"]);
        assert!(!ref_shown(&r, r.workspace("a").unwrap(), WsList::Menus, 1));
    }

    #[test]
    fn a_rename_keeps_the_id_and_the_place() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        rename_workspace(&mut user, &r, "a", "Alpha").unwrap();
        let r = resolved(&user);
        assert_eq!(names(&r), ["Alpha", "b"]);
        assert_eq!(r.workspace("Alpha").unwrap().id, "a");
        assert_eq!(r.workspaces.len(), 2);
    }

    #[test]
    fn only_one_workspace_is_the_default() {
        let mut user = CuiFile::default();
        let r = resolved(&user);
        set_default(&mut user, &r, "a", true).unwrap();
        let r = resolved(&user);
        set_default(&mut user, &r, "b", true).unwrap();
        let r = resolved(&user);
        assert!(!r.workspace("a").unwrap().default);
        assert_eq!(r.default_workspace().unwrap().name, "b");
    }

    #[test]
    fn an_on_switch_macro_uses_a_known_command_or_a_new_one() {
        let mut user = CuiFile::default();
        let mut r = resolved(&user);
        r.commands.push(CommandDef {
            id: "grid".into(),
            name: "Grid".into(),
            macro_: "GRID".into(),
            ..CommandDef::default()
        });
        let tool = |cmd: &str| Tool {
            command: cmd.into(),
            ..Tool::default()
        };
        assert_eq!(command_for(&mut user, &r, &tool("GRID")), "grid");
        let new = command_for(&mut user, &r, &tool("^C^C_GRID;ON"));
        assert!(user.commands.iter().any(|c| c.id == new));
    }

    /// Import copies what a workspace refers to, keeps both of a name
    /// unless told to replace, and lists the new ones.
    #[test]
    fn import_copies_references_and_never_overwrites_unasked() {
        let base = resolved(&CuiFile::default());
        let mut from = CuiFile::default();
        from.menus.push(Menu {
            alias: "theirs".into(),
            title: "Theirs".into(),
            ..Menu::default()
        });
        from.commands.push(CommandDef {
            id: "their-cmd".into(),
            name: "Theirs".into(),
            macro_: "^C^C_LINE".into(),
            ..Default::default()
        });
        let mut same = Workspace::named("a", "other-id");
        same.menus = Some(vec![WsRef::new("theirs")]);
        same.on_switch = vec!["their-cmd".into()];
        from.workspaces.push(same);
        from.workspaces
            .push(Workspace::named("Unticked", "unticked"));
        use super::super::changes::Part;
        use super::super::import::{Clash, Incoming, Item};
        let picked = [Item::Part(Part::Workspace("a".into()))].into();
        let from = Incoming::new(from);

        let mut user = CuiFile::default();
        let added = from
            .apply(&mut user, &base, &picked, Clash::KeepBoth)
            .workspaces;
        assert_eq!(added, ["a-2"]);
        assert!(user.menu("theirs").is_some());
        assert!(user.command("their-cmd").is_some());
        assert!(user.workspace("Unticked").is_none());
        assert_eq!(names(&resolved(&user)), ["a", "b", "a-2"]);

        // Replace: the one there keeps its ID.
        let mut user = CuiFile::default();
        let added = from
            .apply(&mut user, &base, &picked, Clash::Replace)
            .workspaces;
        assert_eq!(added, ["a"]);
        let merged = resolved(&user);
        let a = merged.workspace("a").unwrap();
        assert_eq!(a.id, "a");
        assert!(a.on_switch.contains(&"their-cmd".to_string()));
        assert_eq!(names(&merged), ["a", "b"]);
    }

    /// The Panels list shows every panel; setting one it leaves makes it
    /// an entry of the workspace's own.
    #[test]
    fn every_panel_is_listed_and_an_edit_adds_it() {
        let mut w = Workspace::named("a", "a");
        let all = panels_of(&w);
        assert_eq!(all.len(), known_panels().len());
        assert!(all
            .iter()
            .all(|p| p.display == crate::ui::cui::Tristate::Keep));
        let id = all[3].id.clone();
        panel_mut(&mut w, 3).unwrap().display = crate::ui::cui::Tristate::On;
        assert_eq!(w.panels.len(), 1);
        assert_eq!(w.panels[0].id, id);
        assert_eq!(panels_of(&w).len(), known_panels().len());
        assert_eq!(panels_of(&w)[3].display, crate::ui::cui::Tristate::On);
    }
}
