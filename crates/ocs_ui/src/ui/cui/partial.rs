//! Edits of what a loaded partial file holds, kept in that file: its
//! toolbars, menus, right-click menus, ribbon tabs and panels, commands and
//! workspaces.
//!
//! The edits of `edit`, `edit_ribbon` and `edit_workspace` change the
//! user's file: an element of a partial file is copied there first.
//! [`settle`] takes such a copy out again and puts it in the partial file.
//! What stays the user's: keyboard shortcuts, the tabs shown for a state,
//! the Quick Access Toolbar, the switch list, the workspace OCS starts in,
//! and the layout a workspace was left in (WSAUTOSAVE).

use std::collections::HashMap;

use super::command::{self, CommandDef};
use super::edit::EditError;
use super::edit_toolbox::Files;
use super::merge::{group_alias, put, unprefixed, without_group};
use super::rename::{menu_ids, renamed, Renames};
use super::{CuiFile, Menu, Workspace, WsRef};

pub(super) fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The partial file whose group is in front of `alias`.
pub(super) fn owner(partials: &[CuiFile], alias: &str) -> Option<usize> {
    partials
        .iter()
        .position(|p| without_group(&p.group, alias).is_some())
}

/// The menus a workspace that lists none shows: all but those of the
/// partial files.
pub(super) fn own_menus(resolved: &CuiFile, partials: &[CuiFile]) -> Vec<WsRef> {
    resolved
        .menus
        .iter()
        .filter(|m| owner(partials, &m.alias).is_none())
        .map(|m| WsRef::new(m.alias.clone()))
        .collect()
}

/// The partial file the workspace `id` in effect comes from.
pub(super) fn workspace_owner(partials: &[CuiFile], id: &str) -> Option<usize> {
    partials
        .iter()
        .rposition(|p| p.workspaces.iter().any(|w| same(w.uid(), id)))
}

/// The files an edit left, `user` changed from `before`: what changed in it
/// of a partial file's goes to that file. `resolved` is what was in effect
/// before the edit, `main` the shipped file. An element untouched by the
/// edit stays where it is.
pub fn settle(
    main: &CuiFile,
    before: &CuiFile,
    resolved: &CuiFile,
    user: &mut CuiFile,
    partials: &mut [CuiFile],
) {
    if partials.is_empty() {
        return;
    }
    let mut work = Settling {
        main,
        resolved,
        user,
        partials,
        changed: Vec::new(),
    };
    work.elements(before);
    work.shortcut_menus(before);
    work.workspaces(before);
    work.finish();
}

/// What an earlier version kept in the user's file of the partial file
/// `group` goes to that file. Not its workspaces and right-click menus:
/// those of the user's own look the same.
pub fn settle_older(
    main: &CuiFile,
    resolved: &CuiFile,
    user: &mut CuiFile,
    partials: &mut [CuiFile],
    group: &str,
) {
    // The other files' changes count as known, so they stay.
    let mut before = user.clone();
    let others = |alias: &str| without_group(group, alias).is_none();
    before.commands.retain(|c| others(&c.id));
    before.toolbars.retain(|t| others(&t.alias));
    before.menus.retain(|m| others(&m.alias));
    before.ribbon_panels.retain(|p| others(&p.alias));
    before.ribbon_tabs.retain(|t| others(&t.alias));
    let mut work = Settling {
        main,
        resolved,
        user,
        partials,
        changed: Vec::new(),
    };
    work.elements(&before);
    work.finish();
}

struct Settling<'a> {
    main: &'a CuiFile,
    resolved: &'a CuiFile,
    user: &'a mut CuiFile,
    partials: &'a mut [CuiFile],
    /// The partial files changed, by place.
    changed: Vec<usize>,
}

/// Take out of `list` the elements of a partial file that are not in
/// `before` as they are: each with the place of its file.
fn touched<T: PartialEq>(
    list: &mut Vec<T>,
    before: &[T],
    key: impl Fn(&T) -> &str,
    owner: impl Fn(&str) -> Option<usize>,
) -> Vec<(usize, T)> {
    let mut out = Vec::new();
    let mut kept = Vec::with_capacity(list.len());
    for item in std::mem::take(list) {
        let at = owner(key(&item)).filter(|_| !before.contains(&item));
        match at {
            Some(at) => out.push((at, item)),
            None => kept.push(item),
        }
    }
    *list = kept;
    out
}

impl Settling<'_> {
    /// The commands, toolbars, menus, ribbon panels and tabs with a group
    /// in front.
    fn elements(&mut self, before: &CuiFile) {
        macro_rules! move_all {
            ($list:ident, $key:expr) => {{
                let partials = &*self.partials;
                let moved = touched(&mut self.user.$list, &before.$list, $key, |alias| {
                    owner(partials, alias)
                });
                for (at, item) in moved {
                    let one = CuiFile {
                        $list: vec![item.clone()],
                        ..CuiFile::default()
                    };
                    match self.for_partial(at, one) {
                        Some(mut one) => {
                            for item in std::mem::take(&mut one.$list) {
                                put(&mut self.partials[at].$list, item, $key);
                            }
                        }
                        None => self.user.$list.push(item),
                    }
                }
            }};
        }
        // What the others refer to comes first.
        move_all!(commands, |c| &c.id);
        move_all!(ribbon_panels, |p| &p.alias);
        move_all!(ribbon_tabs, |t| &t.alias);
        move_all!(toolbars, |t| &t.alias);
        move_all!(menus, |m| &m.alias);
        // A menu taken out goes from the file.
        for at in self.changed.clone() {
            self.partials[at].menus.retain(|m| !m.deleted);
        }
    }

    /// The right-click menus: known by the fixed names OCS gives them, in
    /// every file. One the user's file had before the edit is the user's
    /// own.
    fn shortcut_menus(&mut self, before: &CuiFile) {
        let had = |menu: &Menu| {
            before
                .shortcut_menus
                .iter()
                .any(|m| same(&m.alias, &menu.alias))
        };
        let partials = &*self.partials;
        let of = |menu: &Menu| {
            partials
                .iter()
                .rposition(|p| p.shortcut_menus.iter().any(|m| same(&m.alias, &menu.alias)))
                .filter(|_| !had(menu))
        };
        let mut moved = Vec::new();
        self.user.shortcut_menus.retain(|menu| match of(menu) {
            Some(at) => {
                moved.push((at, menu.clone()));
                false
            }
            None => true,
        });
        for (at, menu) in moved {
            let one = CuiFile {
                shortcut_menus: vec![menu.clone()],
                ..CuiFile::default()
            };
            let Some(mut one) = self.for_partial(at, one) else {
                self.user.shortcut_menus.push(menu);
                continue;
            };
            let list = &mut self.partials[at].shortcut_menus;
            for menu in std::mem::take(&mut one.shortcut_menus) {
                put(list, menu, |m| &m.alias);
            }
            list.retain(|m| !m.deleted);
        }
    }

    /// The workspaces: what the edit changed in one goes to its file. The
    /// user's file keeps a copy it had (the layout it was left in lies over
    /// the file's), and one that marks where OCS starts.
    fn workspaces(&mut self, before: &CuiFile) {
        let mut kept = Vec::new();
        for workspace in std::mem::take(&mut self.user.workspaces) {
            let had = before.workspace_by_id(workspace.uid()).cloned();
            let at = workspace_owner(self.partials, workspace.uid());
            let was = self.resolved.workspace_by_id(workspace.uid()).cloned();
            let (Some(at), Some(was), true) = (at, was, had.as_ref() != Some(&workspace)) else {
                kept.push(workspace);
                continue;
            };
            let one = CuiFile {
                workspaces: vec![workspace.clone()],
                ..CuiFile::default()
            };
            let taken = self.for_partial(at, one).is_some_and(|one| {
                one.workspaces
                    .first()
                    .is_some_and(|new| take_changes(&mut self.partials[at], &was, &workspace, new))
            });
            if !taken || had.is_some() || workspace.default {
                kept.push(workspace);
            }
        }
        self.user.workspaces = kept;
    }

    /// `one`, a file with a single element as in effect, as the partial
    /// file at `at` names what it refers to. A command of the user's own
    /// (or of another partial file) it uses is copied into the file; OCS's
    /// own stay referred to. `None` when a name of OCS's or the user's in
    /// it would mean something of the file's own.
    fn for_partial(&mut self, at: usize, mut one: CuiFile) -> Option<CuiFile> {
        let (main, resolved) = (self.main, self.resolved);
        let user = &*self.user;
        let partial = &mut self.partials[at];
        if refers_wrongly(&one, partial) {
            return None;
        }
        copy_own_commands(&mut one, main, resolved, user, partial);
        if !self.changed.contains(&at) {
            self.changed.push(at);
        }
        Some(unprefixed(&one, partial))
    }

    /// The tools written out whole go in the changed files' command lists.
    fn finish(self) {
        for at in self.changed {
            command::adopt(&mut self.partials[at], &self.main.commands);
        }
    }
}

/// Whether a toolbar, menu, tab or panel `one` refers to that is not
/// `partial`'s would be read as `partial`'s, which has one of that name.
pub(super) fn refers_wrongly(one: &CuiFile, partial: &CuiFile) -> bool {
    fn plain<'a>(names: impl Iterator<Item = &'a String>) -> HashMap<String, String> {
        names
            .map(|name| (name.to_ascii_lowercase(), String::from("\0")))
            .collect()
    }
    let group = partial.group.as_str();
    let ungrouped = |name: &&String| without_group(group, name).is_none();
    let mut menus = Vec::new();
    for menu in &partial.menus {
        menu_ids(menu, &mut menus);
    }
    let names = Renames {
        commands: HashMap::new(),
        toolbars: plain(partial.toolbars.iter().map(|t| &t.alias).filter(ungrouped)),
        menus: plain(menus.iter().map(|(alias, _)| alias).filter(ungrouped)),
        ribbon_tabs: plain(
            partial
                .ribbon_tabs
                .iter()
                .map(|t| &t.alias)
                .filter(ungrouped),
        ),
        ribbon_panels: plain(
            partial
                .ribbon_panels
                .iter()
                .map(|p| &p.alias)
                .filter(ungrouped),
        ),
    };
    // What a workspace knew of is no reference.
    let mut one = one.clone();
    for workspace in &mut one.workspaces {
        workspace.known_menus.clear();
        workspace.known_tabs.clear();
    }
    renamed(&one, &names) != one
}

/// `alias` without the group of whichever file it is from.
pub(super) fn plain_id<'a>(alias: &'a str, groups: impl Iterator<Item = &'a str>) -> &'a str {
    groups
        .filter_map(|group| without_group(group, alias))
        .next()
        .unwrap_or(alias)
}

/// Whether two commands are one but for their id and toolbox.
fn same_command(a: &CommandDef, b: &CommandDef) -> bool {
    let bare = |c: &CommandDef| CommandDef {
        id: String::new(),
        group: String::new(),
        ..c.clone()
    };
    bare(a) == bare(b)
}

/// The commands the places of `one` use that are neither `partial`'s nor
/// OCS's go into `partial`, and the places refer to the copies: the id of
/// each before, and of its copy.
pub(super) fn copy_own_commands(
    one: &mut CuiFile,
    main: &CuiFile,
    resolved: &CuiFile,
    user: &CuiFile,
    partial: &mut CuiFile,
) -> Vec<(String, String)> {
    let mut copied = Vec::new();
    let group = partial.group.clone();
    let mut on_switch: Vec<String> = one
        .workspaces
        .iter()
        .flat_map(|w| w.on_switch.iter().cloned())
        .collect();
    let mut copy = |id: &str| -> Option<String> {
        if without_group(&group, id).is_some() {
            return None;
        }
        let ambiguous = partial.command(id).is_some();
        if main.command(id).is_some() && !ambiguous {
            return None;
        }
        let command = user.command(id).or_else(|| resolved.command(id))?.clone();
        // A copy made before is used again.
        if let Some(have) = partial.commands.iter().find(|c| same_command(c, &command)) {
            copied.push((id.to_string(), have.id.clone()));
            return Some(have.id.clone());
        }
        // `ET:x` of another file is `x` here.
        let other = id.split_once(':').map(|(group, _)| group);
        let plain = plain_id(id, other.into_iter());
        let taken = |id: &str| partial.command(id).is_some() || main.command(id).is_some();
        let own = if taken(plain) {
            super::ids::new_command_id(plain, taken)
        } else {
            plain.to_string()
        };
        let toolbox = plain_id(&command.group, other.into_iter()).to_string();
        partial.commands.push(CommandDef {
            id: own.clone(),
            group: toolbox,
            ..command
        });
        copied.push((id.to_string(), own.clone()));
        Some(own)
    };
    command::for_each_tool(one, &mut |tool| {
        if tool.cmd.is_empty() {
            // Written out whole: one of the user's own commands, unless it
            // is one of OCS's.
            let found = (!main.commands.iter().any(|c| command::agrees(tool, c)))
                .then(|| user.commands.iter().find(|c| command::agrees(tool, c)))
                .flatten();
            let Some(found) = found else {
                return;
            };
            if tool.title != found.name && !tool.title.is_empty() {
                tool.label = tool.title.clone();
            }
            tool.cmd = found.id.clone();
        }
        if let Some(own) = copy(&tool.cmd) {
            tool.cmd = own;
        }
    });
    for id in &mut on_switch {
        if let Some(own) = copy(id) {
            *id = own;
        }
    }
    let mut on_switch = on_switch.into_iter();
    for id in one.workspaces.iter_mut().flat_map(|w| &mut w.on_switch) {
        if let Some(new) = on_switch.next() {
            *id = new;
        }
    }
    copied
}

/// What the edit changed in a workspace (from `was`, in effect before, to
/// `now`) in `partial`'s own; `new` is `now` with the names of `partial`.
fn take_changes(partial: &mut CuiFile, was: &Workspace, now: &Workspace, new: &Workspace) -> bool {
    let Some(own) = partial
        .workspaces
        .iter_mut()
        .rfind(|w| same(w.uid(), now.uid()))
    else {
        return false;
    };
    macro_rules! take {
        ($($field:ident),*) => {
            $(if now.$field != was.$field {
                own.$field = new.$field.clone();
            })*
        };
    }
    take!(
        description,
        menubar,
        ribbon,
        toolbars,
        qat,
        button_size,
        panels,
        stacks,
        kept_panels,
        on_switch,
        attrs,
        extra
    );
    if now.menus != was.menus {
        own.menus = new.menus.clone();
        own.known_menus = new.known_menus.clone();
    }
    if now.ribbon_tabs != was.ribbon_tabs {
        own.ribbon_tabs = new.ribbon_tabs.clone();
        own.known_tabs = new.known_tabs.clone();
    }
    if now.name != was.name {
        // It stays the same workspace under its new name.
        own.id = now.uid().to_string();
        let old = std::mem::replace(&mut own.name, new.name.clone());
        for entry in partial.workspace_list.iter_mut().flatten() {
            if !entry.is_separator() && same(&entry.name, &old) {
                entry.name = new.name.clone();
            }
        }
    }
    true
}

/// Delete toolbar `alias` (`ET:TB_Blocks`) from the partial file it is in.
pub fn delete_toolbar(files: Files<'_>, alias: &str) -> Result<(), EditError> {
    let at = owner(files.partials, alias).ok_or(EditError::Missing)?;
    let partial = &mut files.partials[at];
    let group = partial.group.clone();
    partial
        .toolbars
        .retain(|t| !same(&group_alias(&group, &t.alias), alias));
    files.user.toolbars.retain(|t| !same(&t.alias, alias));
    Ok(())
}

/// Delete pull-down menu `alias` from the partial file it is in.
pub fn delete_menu(files: Files<'_>, alias: &str) -> Result<(), EditError> {
    let at = owner(files.partials, alias).ok_or(EditError::Missing)?;
    let partial = &mut files.partials[at];
    let group = partial.group.clone();
    partial
        .menus
        .retain(|m| !same(&group_alias(&group, &m.alias), alias));
    files.user.menus.retain(|m| !same(&m.alias, alias));
    Ok(())
}

/// Delete ribbon panel `alias` from the partial file it is in, and from the
/// tabs that show it.
pub fn delete_panel(files: Files<'_>, alias: &str) -> Result<(), EditError> {
    let at = owner(files.partials, alias).ok_or(EditError::Missing)?;
    let partial = &mut files.partials[at];
    let group = partial.group.clone();
    let is = |own: &str| same(&group_alias(&group, own), alias);
    partial.ribbon_panels.retain(|p| !is(&p.alias));
    for tab in &mut partial.ribbon_tabs {
        tab.panels.retain(|p| !is(p));
    }
    files.user.ribbon_panels.retain(|p| !same(&p.alias, alias));
    for tab in &mut files.user.ribbon_tabs {
        tab.panels.retain(|p| !same(p, alias));
    }
    Ok(())
}

/// Delete ribbon tab `alias` from the partial file it is in, and from the
/// workspaces that show it. Its panels stay.
pub fn delete_tab(files: Files<'_>, alias: &str) -> Result<(), EditError> {
    let at = owner(files.partials, alias).ok_or(EditError::Missing)?;
    let partial = &mut files.partials[at];
    let group = partial.group.clone();
    let is = |own: &str| same(&group_alias(&group, own), alias);
    partial.ribbon_tabs.retain(|t| !is(&t.alias));
    for tabs in partial
        .workspaces
        .iter_mut()
        .flat_map(|w| &mut w.ribbon_tabs)
    {
        tabs.retain(|t| !is(&t.id));
    }
    for rule in &mut partial.tab_rules {
        rule.tabs.retain(|t| !is(t));
    }
    files.user.ribbon_tabs.retain(|t| !same(&t.alias, alias));
    for tabs in files
        .user
        .workspaces
        .iter_mut()
        .flat_map(|w| &mut w.ribbon_tabs)
    {
        tabs.retain(|t| !same(&t.id, alias));
    }
    Ok(())
}

/// Delete the workspace with ID `id` from the partial file it is in; nothing
/// when it is in none. Answers whether it was in one.
pub fn delete_workspace(partials: &mut [CuiFile], id: &str) -> bool {
    let Some(at) = workspace_owner(partials, id) else {
        return false;
    };
    let partial = &mut partials[at];
    let (gone, kept): (Vec<Workspace>, Vec<Workspace>) =
        std::mem::take(&mut partial.workspaces)
            .into_iter()
            .partition(|w| same(w.uid(), id));
    partial.workspaces = kept;
    if let Some(list) = &mut partial.workspace_list {
        list.retain(|e| e.is_separator() || !gone.iter().any(|w| same(&e.name, &w.name)));
    }
    true
}

/// Give toolbar `alias` of a partial file the alias `to` (typed with or
/// without the group), and what refers to it. Its new alias in effect.
pub fn rename_toolbar(
    files: Files<'_>,
    resolved: &CuiFile,
    alias: &str,
    to: &str,
) -> Result<String, EditError> {
    let at = owner(files.partials, alias).ok_or(EditError::Missing)?;
    let partial = &mut files.partials[at];
    let to = to.trim();
    let plain = without_group(&partial.group, to).unwrap_or(to).to_string();
    let shown = group_alias(&partial.group, &plain);
    if plain.is_empty() || (!same(&shown, alias) && resolved.toolbar(&shown).is_some()) {
        return Err(EditError::AliasTaken);
    }
    let own = partial
        .toolbars
        .iter()
        .map(|t| t.alias.clone())
        .find(|own| same(&group_alias(&partial.group, own), alias))
        .ok_or(EditError::Missing)?;
    let names = |from: &str, to: &str| Renames {
        toolbars: HashMap::from([(from.to_ascii_lowercase(), to.to_string())]),
        ..Renames::default()
    };
    *partial = renamed(partial, &names(&own, &plain));
    *files.user = renamed(files.user, &names(alias, &shown));
    Ok(shown)
}

#[cfg(test)]
#[path = "partial_tests.rs"]
mod tests;
