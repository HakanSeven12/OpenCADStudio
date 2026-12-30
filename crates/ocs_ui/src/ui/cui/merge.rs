//! The customization in effect: the shipped file, the partial files loaded
//! with CUILOAD, and the user's edits, resolved into one [`CuiFile`].
//!
//! Order: main, then the partials in load order, then the user's file. A
//! partial's aliases get its group name in front (`ET:Blocks`), its flyout
//! targets and workspace entries too, so two groups never clash. The user's
//! file replaces a toolbar, menu or workspace with the same alias or name
//! whole, and adds the ones that are new. A partial's workspace with a name
//! in use shows with its group behind it (`3D Modeling (ET)`). Commands merge the same way, by
//! id; then every button and menu item is filled from its command.
//!
//! A tool a partial or the user's file still holds written out whole is
//! taken into the command list (see [`super::command::adopt`]) as the file
//! is added: what it kept apart is in [`Cui::kept_apart`].

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};

use super::command::{self, CommandDef, Kept};
use super::partial::{own_menus, owner, workspace_owner};
use super::rename::{menu_ids, renamed, Renames};
use super::{CuiFile, ToolbarItem, ToolboxIndex};
use crate::ui::popup::context_menu::MenuCustomization;

/// Which state of the customization a list was worked out for: equal only
/// to its own copies.
#[derive(Clone, Debug, Default)]
pub struct Revision(std::sync::Arc<()>);

impl PartialEq for Revision {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The customization files in effect, and what they resolve to.
#[derive(Clone, Debug, Default)]
pub struct Cui {
    main: CuiFile,
    /// In load order. Each group appears once.
    partials: Vec<CuiFile>,
    user: CuiFile,
    resolved: CuiFile,
    /// The toolboxes of `resolved` with their tools, for the Command List:
    /// worked out once per change, not each time the list is drawn.
    toolboxes: ToolboxIndex,
    /// What taking the partial and user files' whole tools into the
    /// command list kept apart, by file (its group, or empty for the
    /// user's): shown once in the Customize window.
    kept_apart: Vec<(String, Kept)>,
    /// The shipped and partial files merged, without the user's: what a
    /// revert goes back to.
    below_user: CuiFile,
    /// The ribbon tabs that come with OCS (see `CuiFile::shipped_tabs`).
    shipped_tabs: Vec<String>,
    /// Where each partial file came from, by its group in lower case.
    origins: BTreeMap<String, Origin>,
    /// The print of each partial file's text, in the order of `partials`.
    prints: Vec<String>,
    /// What each partial file has a double-click and the mouse buttons run,
    /// in effect or not: the Mouse page shows it under the file.
    mouse: Vec<super::mouse::OfPartial>,
    /// Another one after each change (see [`Self::revision`]).
    revision: Revision,
}

/// Where a loaded partial file came from: OCS edits a copy of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Origin {
    /// The file; `None` when it is not known (loaded by an earlier version,
    /// or in a browser).
    #[serde(default)]
    pub path: Option<String>,
    /// The print of the file as it was last read or written.
    #[serde(default)]
    pub file: String,
    /// The print of OCS's copy at that moment: another now, the copy has
    /// changes that are not in the file.
    #[serde(default)]
    pub copy: String,
}

/// A short print of `bytes`: another for other bytes.
pub fn print_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Cui {
    pub fn new(main: CuiFile, partials: Vec<CuiFile>, user: CuiFile) -> Cui {
        let mut cui = Cui {
            main,
            partials: Vec::new(),
            user: CuiFile::default(),
            resolved: CuiFile::default(),
            toolboxes: ToolboxIndex::new(),
            kept_apart: Vec::new(),
            below_user: CuiFile::default(),
            shipped_tabs: Vec::new(),
            mouse: Vec::new(),
            revision: Revision::default(),
            origins: BTreeMap::new(),
            prints: Vec::new(),
        };
        for partial in partials {
            cui.add_partial(partial);
        }
        cui.read_user(user);
        cui
    }

    /// What taking the files' whole tools into the command list kept
    /// apart: a command of its own made for a place whose help or picture
    /// differs from the command with its macro. By file: a partial's group,
    /// or empty for the user's.
    pub fn kept_apart(&self) -> &[(String, Kept)] {
        &self.kept_apart
    }

    /// The commands under the user's file: the shipped and partial ones.
    /// A command among them is reverted, never deleted.
    pub fn base_commands(&self) -> &[CommandDef] {
        &self.below_user.commands
    }

    /// The shipped and partial files merged, without the user's.
    pub fn below_user(&self) -> &CuiFile {
        &self.below_user
    }

    /// The shipped file alone.
    pub fn shipped() -> Cui {
        Cui::new(super::main_cui().clone(), Vec::new(), CuiFile::default())
    }

    /// What is in effect.
    pub fn resolved(&self) -> &CuiFile {
        &self.resolved
    }

    /// The toolboxes in effect in order, each with the places of its tools
    /// in the commands of [`Cui::resolved`].
    pub fn toolboxes(&self) -> &[(String, Vec<usize>)] {
        &self.toolboxes
    }

    /// What no other state of the customization has: a list worked out for
    /// it holds as long as it is the same.
    pub fn revision(&self) -> Revision {
        self.revision.clone()
    }

    pub fn main(&self) -> &CuiFile {
        &self.main
    }

    /// Whether the ribbon tabs were told (see [`Self::set_shipped_tabs`]).
    pub fn has_shipped_tabs(&self) -> bool {
        !self.shipped_tabs.is_empty()
    }

    /// The ribbon tabs that come with OCS and those of the plugins, by id:
    /// a workspace listing its tabs gets one added since it was written.
    pub fn set_shipped_tabs(&mut self, tabs: Vec<String>) {
        if self.shipped_tabs != tabs {
            self.shipped_tabs = tabs;
            self.resolve();
        }
    }

    pub fn user(&self) -> &CuiFile {
        &self.user
    }

    pub fn partials(&self) -> &[CuiFile] {
        &self.partials
    }

    /// What partial file `group` has a double-click and the mouse buttons
    /// run, its commands by their names in effect.
    pub fn mouse_of(&self, group: &str) -> Option<&super::mouse::OfPartial> {
        self.mouse
            .iter()
            .find(|m| m.group.eq_ignore_ascii_case(group))
    }

    /// The groups of the partial files, in the order they were loaded.
    pub fn partial_groups(&self) -> Vec<String> {
        self.partials.iter().map(|p| p.group.clone()).collect()
    }

    /// Whether `alias` (a menu, toolbar or tab) comes from a partial file:
    /// it has that file's group in front (`ET:Blocks`).
    pub fn from_partial(&self, alias: &str) -> bool {
        owner(&self.partials, alias).is_some()
    }

    /// Load a partial file, replacing a loaded one of the same group.
    /// Answers whether one was replaced.
    pub fn load_partial(&mut self, partial: CuiFile) -> bool {
        let replaced = self.add_partial(partial);
        self.resolve();
        replaced
    }

    /// The partial files edited in place (same groups, same order) and the
    /// user's file, in one go.
    pub fn set_edited(&mut self, user: CuiFile, partials: Vec<CuiFile>) {
        if partials.len() == self.partials.len() {
            for (at, partial) in partials.into_iter().enumerate() {
                if partial != self.partials[at] {
                    self.prints[at] = text_print(&partial);
                    self.partials[at] = partial;
                }
            }
        }
        self.set_user(user);
    }

    /// Unload the partial group `group`. Answers whether it was loaded.
    pub fn unload_partial(&mut self, group: &str) -> bool {
        let Some(at) = self.partial_at(group) else {
            return false;
        };
        self.partials.remove(at);
        self.prints.remove(at);
        self.origins.remove(&group.to_ascii_lowercase());
        self.resolve();
        true
    }

    fn partial_at(&self, group: &str) -> Option<usize> {
        self.partials
            .iter()
            .position(|partial| partial.group.eq_ignore_ascii_case(group))
    }

    /// The loaded partial file of `group`.
    pub fn partial(&self, group: &str) -> Option<&CuiFile> {
        self.partial_at(group).map(|at| &self.partials[at])
    }

    /// The workspaces of the partial file of `group`, by their names in
    /// effect.
    pub fn workspaces_of(&self, group: &str) -> Vec<String> {
        let Some(partial) = self.partial(group) else {
            return Vec::new();
        };
        partial
            .workspaces
            .iter()
            .filter_map(|w| self.resolved.workspace_by_id(w.uid()))
            .map(|w| w.name.clone())
            .collect()
    }

    /// Where the loaded partial files came from, by group in lower case.
    pub fn origins(&self) -> &BTreeMap<String, Origin> {
        &self.origins
    }

    /// The partial file of `group` is as the file `path` holds it, whose
    /// print is `file`: it was just read from it, or written to it.
    pub fn set_origin(&mut self, group: &str, path: Option<String>, file: String) {
        if let Some(at) = self.partial_at(group) {
            let copy = self.prints[at].clone();
            self.origins
                .insert(group.to_ascii_lowercase(), Origin { path, file, copy });
        }
    }

    /// The origins as they were kept, of the files that are loaded; `read`
    /// is the print of each copy as it was on disk. A copy without changes
    /// stays so when this version writes it another way than the one that
    /// saved it.
    pub fn take_in_origins(
        &mut self,
        kept: BTreeMap<String, Origin>,
        read: &HashMap<String, String>,
    ) {
        for (group, mut origin) in kept {
            let group = group.to_ascii_lowercase();
            if let Some(known) = self.origins.get_mut(&group) {
                if read.get(&group) == Some(&origin.copy) {
                    origin.copy.clone_from(&known.copy);
                }
                *known = origin;
            }
        }
    }

    /// Whether the partial file of `group` has changes that are not in the
    /// file it came from.
    pub fn unsaved(&self, group: &str) -> bool {
        self.partial_at(group).is_some_and(|at| {
            self.origins
                .get(&group.to_ascii_lowercase())
                .is_some_and(|origin| origin.copy != self.prints[at])
        })
    }

    /// Replace the user's file (an edit, or a fresh read). A tool it holds
    /// written out whole is taken into the command list first.
    pub fn set_user(&mut self, mut user: CuiFile) {
        // An edit's new tool that differs from the command with its macro
        // gets one of its own without a note: the user just made it so. A
        // tool is bound to a shipped command, never to a partial's: the
        // user's file keeps working when the partial is unloaded.
        command::adopt(&mut user, &self.main.commands);
        self.user = user;
        self.resolve();
        // What is as the files below have it is no change of the user's.
        if super::changes::drop_unchanged(&mut self.user, &self.below_user) {
            self.resolve();
        }
    }

    /// The right-click changes an earlier version kept in its settings, as
    /// the user's Default and Edit menus made from the shipped ones.
    pub fn take_in_context_menu(&mut self, custom: &MenuCustomization) {
        let shipped = |alias| self.main.shortcut_menu(alias).cloned().unwrap_or_default();
        let (default, edit) = super::shortcut::migrate(
            custom,
            &shipped(super::shortcut::DEFAULT),
            &shipped(super::shortcut::EDIT),
        );
        let mut user = self.user.clone();
        put(&mut user.shortcut_menus, default, |m| &m.alias);
        put(&mut user.shortcut_menus, edit, |m| &m.alias);
        self.set_user(user);
    }

    /// The user's file as read: [`Cui::set_user`], noting what was kept
    /// apart.
    fn read_user(&mut self, mut user: CuiFile) {
        let kept = command::adopt(&mut user, &self.main.commands);
        self.kept_apart
            .extend(kept.into_iter().map(|k| (String::new(), k)));
        self.set_user(user);
    }

    /// Forget what was kept apart, once it has been shown.
    pub fn clear_kept_apart(&mut self) {
        self.kept_apart.clear();
    }

    /// A workspace of `partial` whose ID the main file or another partial
    /// file has too gets the group in front of it: both stay.
    fn own_workspace_ids(&self, partial: &mut CuiFile) {
        let group = partial.group.clone();
        let others = self
            .partials
            .iter()
            .filter(|p| !p.group.eq_ignore_ascii_case(&group));
        let taken: Vec<&str> = std::iter::once(&self.main)
            .chain(others)
            .flat_map(|file| file.workspaces.iter().map(super::Workspace::uid))
            .collect();
        for workspace in &mut partial.workspaces {
            let id = workspace.uid();
            if taken.iter().any(|t| t.eq_ignore_ascii_case(id)) {
                workspace.id = group_alias(&group, id);
            }
        }
    }

    fn add_partial(&mut self, mut partial: CuiFile) -> bool {
        let kept = command::adopt(&mut partial, &self.main.commands);
        let group = partial.group.clone();
        self.own_workspace_ids(&mut partial);
        self.kept_apart
            .extend(kept.into_iter().map(|k| (group.clone(), k)));
        let print = text_print(&partial);
        self.origins.insert(
            group.to_ascii_lowercase(),
            Origin {
                copy: print.clone(),
                ..Origin::default()
            },
        );
        match self.partial_at(&group) {
            Some(at) => {
                self.partials[at] = partial;
                self.prints[at] = print;
                true
            }
            None => {
                self.partials.push(partial);
                self.prints.push(print);
                false
            }
        }
    }

    fn resolve(&mut self) {
        let shipped_lists = shipped_lists(&self.main);
        for workspace in &mut self.user.workspaces {
            follow_shipped_list(workspace, &shipped_lists);
        }
        let mut out = self.main.clone();
        out.workspaces = std::mem::take(&mut out.workspaces)
            .into_iter()
            .map(keyed)
            .collect();
        self.mouse.clear();
        // Ctrl+click is the right button itself on a Mac: it keeps the
        // right-click menu.
        if cfg!(target_os = "macos") {
            super::mouse::drop_slot(
                &mut out.mouse_buttons,
                super::mouse::group_for(false, true),
                super::mouse::RIGHT,
            );
        }
        for partial in &self.partials {
            let partial = prefixed(partial);
            put_commands(&mut out.commands, partial.commands);
            out.toolboxes.extend(partial.toolboxes);
            for toolbar in partial.toolbars {
                put(&mut out.toolbars, toolbar, |t| &t.alias);
            }
            for menu in partial.menus {
                put(&mut out.menus, menu, |m| &m.alias);
            }
            for menu in partial.shortcut_menus {
                put(&mut out.shortcut_menus, menu, |m| &m.alias);
            }
            for mut workspace in partial.workspaces {
                // The workspace OCS starts in is the user's to say, not a
                // loaded file's.
                workspace.default = false;
                put(&mut out.workspaces, keyed(workspace), |w| &w.id);
            }
            for panel in partial.ribbon_panels {
                put(&mut out.ribbon_panels, panel, |p| &p.alias);
            }
            for tab in partial.ribbon_tabs {
                put(&mut out.ribbon_tabs, tab, |t| &t.alias);
            }
            free_keys(&mut out.accelerators, &partial.accelerators);
            let mouse = super::mouse::OfPartial {
                group: partial.group.clone(),
                double_clicks: partial.double_clicks,
                mouse_buttons: partial.mouse_buttons,
            };
            super::mouse::fill(&mut out, &mouse);
            super::object_props::fill(&mut out, &partial.object_props);
            self.mouse.push(mouse);
            // A partial file's rule adds its tabs to the rule.
            for rule in partial.tab_rules {
                match out.tab_rules.iter_mut().find(|r| r.rule == rule.rule) {
                    Some(have) => {
                        for tab in rule.tabs {
                            if !has(&have.tabs, &tab) {
                                have.tabs.push(tab);
                            }
                        }
                    }
                    None => out.tab_rules.push(rule),
                }
            }
        }
        out.accelerators.retain(|a| !a.key.is_empty());
        tell_workspaces_apart(&mut out, &self.main, &self.partials, &self.user);
        self.below_user = out.clone();
        let user = self.user.clone();
        let user_list = self.user.workspace_list.as_ref();
        put_commands(&mut out.commands, user.commands);
        user_toolboxes(&mut out, &user.toolboxes, &self.partials);
        for toolbar in user.toolbars {
            put(&mut out.toolbars, toolbar, |t| &t.alias);
        }
        for menu in user.menus {
            put(&mut out.menus, menu, |m| &m.alias);
        }
        for menu in user.shortcut_menus {
            put(&mut out.shortcut_menus, menu, |m| &m.alias);
        }
        // A menu the user took out goes.
        out.menus.retain(|m| !m.deleted);
        out.shortcut_menus.retain(|m| !m.deleted);
        for workspace in user.workspaces {
            put(&mut out.workspaces, keyed(workspace), |w| &w.id);
        }
        tell_workspaces_apart(&mut out, &self.main, &self.partials, &self.user);
        // A main-file workspace the user's list leaves out was removed,
        // unless it came after the list was written.
        if let Some(list) = user_list {
            let main = &self.main;
            let known = &self.user.workspace_known;
            out.workspaces.retain(|w| {
                let listed = list.iter().any(|e| e.name.eq_ignore_ascii_case(&w.name));
                let shipped = main
                    .workspaces
                    .iter()
                    .any(|m| m.uid().eq_ignore_ascii_case(&w.id));
                let newer = !known.is_empty() && !has(known, &w.id);
                listed || !shipped || newer
            });
        }
        for panel in user.ribbon_panels {
            put(&mut out.ribbon_panels, panel, |p| &p.alias);
        }
        for tab in user.ribbon_tabs {
            put(&mut out.ribbon_tabs, tab, |t| &t.alias);
        }
        // The user's rule is the whole rule.
        for rule in user.tab_rules {
            match out.tab_rules.iter_mut().find(|r| r.rule == rule.rule) {
                Some(have) => *have = rule,
                None => out.tab_rules.push(rule),
            }
        }
        if user.qat.is_some() {
            out.qat = user.qat;
        }
        keys_over(&mut out.accelerators, &user.accelerators);
        super::mouse::lay_over(&mut out, user.double_clicks, user.mouse_buttons);
        super::object_props::lay_over(&mut out, user.object_props);
        out.accelerators.retain(|a| !a.key.is_empty());
        workspace_toolbars_by_alias(&mut out);
        out.shipped_tabs = self.shipped_tabs.clone();
        out.shipped_lists = shipped_lists;
        own_menus_for_all(&mut out, &self.partials);
        add_newer_entries(&mut out, &self.main, &self.partials);
        add_plugin_tabs(&mut out, &self.main);
        take_out_deleted(&mut out);
        out.workspace_list = Some(switch_list(&self.main, &self.partials, user_list, &out));
        command::resolve(&mut out);
        self.toolboxes = out.toolbox_index();
        self.resolved = out;
        self.revision = Revision::default();
    }
}

/// The print of a partial file as OCS writes it.
fn text_print(partial: &CuiFile) -> String {
    print_of(super::xml::write(partial).as_bytes())
}

/// A workspace's toolbar named by its ID (a file made elsewhere refers to
/// the toolbars of the file below so) goes by that toolbar's alias, as the
/// toolbar places do.
fn workspace_toolbars_by_alias(out: &mut CuiFile) {
    let by_uid: Vec<(String, String)> = out
        .toolbars
        .iter()
        .filter(|t| !t.uid.is_empty() && !t.uid.eq_ignore_ascii_case(&t.alias))
        .map(|t| (t.uid.clone(), t.alias.clone()))
        .collect();
    if by_uid.is_empty() {
        return;
    }
    for workspace in &mut out.workspaces {
        for shown in &mut workspace.toolbars {
            if let Some((_, alias)) = by_uid
                .iter()
                .find(|(uid, _)| uid.eq_ignore_ascii_case(&shown.alias))
            {
                shown.alias = alias.clone();
            }
        }
    }
}

/// A workspace with its ID filled in (its name when the file has none):
/// workspaces are matched by ID, so a renamed one still replaces its
/// original.
fn keyed(mut workspace: super::Workspace) -> super::Workspace {
    if workspace.id.trim().is_empty() {
        workspace.id = workspace.name.clone();
    }
    workspace
}

/// A partial file's workspace whose name another one has shows with its
/// group behind it: `3D Modeling (ET)`. The main file's keep their names,
/// and their names stay theirs when the user took them out or renamed them;
/// so do the user's own.
fn tell_workspaces_apart(out: &mut CuiFile, main: &CuiFile, partials: &[CuiFile], user: &CuiFile) {
    if partials.is_empty() {
        return;
    }
    let mut taken: Vec<String> = main
        .workspaces
        .iter()
        .chain(&user.workspaces)
        .filter(|w| workspace_owner(partials, w.uid()).is_none())
        .map(|w| w.name.to_lowercase())
        .collect();
    for at in 0..out.workspaces.len() {
        let Some(owner) = workspace_owner(partials, &out.workspaces[at].id) else {
            continue;
        };
        let name = out.workspaces[at].name.clone();
        if taken.contains(&name.to_lowercase()) {
            let named = format!("{name} ({})", partials[owner].group);
            let shown = super::ids::numbered(&named, "-", |name| {
                taken.contains(&name.to_lowercase())
                    || out
                        .workspaces
                        .iter()
                        .enumerate()
                        .any(|(i, w)| i != at && w.name.eq_ignore_ascii_case(name))
            });
            out.workspaces[at].name = shown;
        }
        taken.push(out.workspaces[at].name.to_lowercase());
    }
}

/// The switch list of a partial file, its workspaces by their names in
/// effect.
fn shown_list(partial: &CuiFile, out: &CuiFile) -> Vec<super::WsListEntry> {
    partial
        .switch_list()
        .into_iter()
        .filter_map(|mut entry| {
            if !entry.is_separator() {
                let own = partial.workspace(&entry.name)?;
                entry.name = out.workspace_by_id(own.uid())?.name.clone();
            }
            Some(entry)
        })
        .collect()
}

/// Replace the item with `key`'s alias in place, or add it at the end.
pub(super) fn put<T>(list: &mut Vec<T>, item: T, key: impl Fn(&T) -> &String) {
    let alias = key(&item).clone();
    match list
        .iter_mut()
        .find(|known| key(known).eq_ignore_ascii_case(&alias))
    {
        Some(known) => *known = item,
        None => list.push(item),
    }
}

/// [`put`] for each of `commands`: the list is long, so what is in it is
/// looked up by id.
fn put_commands(list: &mut Vec<CommandDef>, commands: Vec<CommandDef>) {
    if commands.is_empty() {
        return;
    }
    let mut at: HashMap<String, usize> = HashMap::with_capacity(list.len());
    for (index, command) in list.iter().enumerate() {
        at.entry(command.id.to_ascii_lowercase()).or_insert(index);
    }
    for command in commands {
        match at.entry(command.id.to_ascii_lowercase()) {
            Entry::Occupied(known) => list[*known.get()] = command,
            Entry::Vacant(new) => {
                new.insert(list.len());
                list.push(command);
            }
        }
    }
}

/// `alias` without `group` in front (`ET:Blocks` → `Blocks`); `None` when
/// it is not of that group.
pub fn without_group<'a>(group: &str, alias: &'a str) -> Option<&'a str> {
    let start = alias.get(..group.len())?;
    (!group.is_empty() && start.eq_ignore_ascii_case(group))
        .then(|| alias[group.len()..].strip_prefix(':'))
        .flatten()
}

/// The alias `alias` of group `group`: `group:alias`, once.
pub fn group_alias(group: &str, alias: &str) -> String {
    if group.is_empty() || without_group(group, alias).is_some() {
        alias.to_string()
    } else {
        format!("{group}:{alias}")
    }
}

/// Whether `a` and `b` are one key, however it is written (`SHIFT+CTRL+S`
/// is `Ctrl+Shift+S`).
pub(super) fn same_key(a: &str, b: &str) -> bool {
    let plain = |k: &str| {
        let k = k.replace(' ', "").to_ascii_lowercase();
        // The key itself is last (`Ctrl++` is Ctrl and the plus).
        let at = k
            .char_indices()
            .rev()
            .skip(1)
            .find(|(_, c)| *c == '+')
            .map_or(0, |(at, _)| at + 1);
        let mut held: Vec<String> = k[..at]
            .split('+')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect();
        held.sort_unstable();
        (held, k[at..].to_string())
    };
    plain(a) == plain(b)
}

/// A partial file's keyboard shortcuts, those on a key nothing in `out`
/// has: loading a file takes no key away.
fn free_keys(out: &mut Vec<super::Accelerator>, partial: &[super::Accelerator]) {
    for accelerator in partial {
        if !accelerator.key.is_empty() && !out.iter().any(|a| same_key(&a.key, &accelerator.key)) {
            out.push(accelerator.clone());
        }
    }
}

/// `over`'s keyboard shortcuts over those in `out`: a command `over` gives
/// keys (or takes them away, with an empty key) has only those, and a key
/// `over` gives runs only its command.
fn keys_over(out: &mut Vec<super::Accelerator>, over: &[super::Accelerator]) {
    out.retain(|have| {
        !over.iter().any(|a| {
            a.command.eq_ignore_ascii_case(&have.command)
                || (!a.key.is_empty() && same_key(&a.key, &have.key))
        })
    });
    out.extend(over.iter().cloned());
}

/// A partial file with its group name in front of every alias it defines
/// and every alias it refers to among its own toolbars: as it is in effect.
pub fn prefixed(partial: &CuiFile) -> CuiFile {
    let group = partial.group.as_str();
    fn names<'a>(group: &str, own: impl Iterator<Item = &'a String>) -> HashMap<String, String> {
        own.map(|alias| (alias.to_ascii_lowercase(), group_alias(group, alias)))
            .collect()
    }
    let mut menus = Vec::new();
    for menu in &partial.menus {
        menu_ids(menu, &mut menus);
    }
    let to = Renames {
        commands: names(group, partial.commands.iter().map(|c| &c.id)),
        toolbars: names(group, partial.toolbars.iter().map(|t| &t.alias)),
        menus: names(group, menus.iter().map(|(alias, _)| alias)),
        ribbon_tabs: names(group, partial.ribbon_tabs.iter().map(|t| &t.alias)),
        ribbon_panels: names(group, partial.ribbon_panels.iter().map(|p| &p.alias)),
    };
    let mut out = renamed(partial, &to);
    for command in &mut out.commands {
        command.group = group_alias(group, &command.group);
    }
    // Its right-click menus are its own too: one the file knows by an alias
    // alone keeps showing for that alias.
    for menu in &mut out.shortcut_menus {
        if menu.aliases.is_empty() {
            menu.aliases = vec![menu.alias.clone()];
        }
        menu.alias = group_alias(group, &menu.alias);
    }
    // Its toolboxes are its own: a main toolbox of the same name is another.
    for toolbox in &mut out.toolboxes {
        toolbox.name = group_alias(group, &toolbox.name);
    }
    for toolbar in &mut out.toolbars {
        if !toolbar.uid.is_empty() {
            toolbar.uid = group_alias(group, &toolbar.uid);
        }
        for item in &mut toolbar.items {
            if let ToolbarItem::Flyout(flyout) = item {
                flyout.id = group_alias(group, &flyout.id);
            }
        }
    }
    out
}

/// Elements of partial file `partial` as they are in effect (`file`), named
/// as in that file: the reverse of [`prefixed`].
pub fn unprefixed(file: &CuiFile, partial: &CuiFile) -> CuiFile {
    let group = partial.group.as_str();
    /// The names the file gives what it holds, by the ones in effect; a
    /// new one goes without the group.
    fn names<'a>(
        group: &str,
        own: impl Iterator<Item = &'a String>,
        new: impl Iterator<Item = &'a String>,
    ) -> HashMap<String, String> {
        let mut out: HashMap<String, String> = new
            .filter_map(|name| {
                let plain = without_group(group, name)?;
                Some((name.to_ascii_lowercase(), plain.to_string()))
            })
            .collect();
        out.extend(own.map(|name| (group_alias(group, name).to_ascii_lowercase(), name.clone())));
        out
    }
    let menus = |file: &CuiFile| {
        let mut out = Vec::new();
        for menu in &file.menus {
            menu_ids(menu, &mut out);
        }
        out
    };
    let (own_menus, new_menus) = (menus(partial), menus(file));
    let to = Renames {
        commands: names(
            group,
            partial.commands.iter().map(|c| &c.id),
            file.commands.iter().map(|c| &c.id),
        ),
        toolbars: names(
            group,
            partial.toolbars.iter().map(|t| &t.alias),
            file.toolbars.iter().map(|t| &t.alias),
        ),
        menus: names(
            group,
            own_menus.iter().map(|(alias, _)| alias),
            new_menus.iter().map(|(alias, _)| alias),
        ),
        ribbon_tabs: names(
            group,
            partial.ribbon_tabs.iter().map(|t| &t.alias),
            file.ribbon_tabs.iter().map(|t| &t.alias),
        ),
        ribbon_panels: names(
            group,
            partial.ribbon_panels.iter().map(|p| &p.alias),
            file.ribbon_panels.iter().map(|p| &p.alias),
        ),
    };
    let plain = |name: &mut String| {
        if let Some(own) = without_group(group, name) {
            *name = own.to_string();
        }
    };
    let mut out = renamed(file, &to);
    for command in &mut out.commands {
        plain(&mut command.group);
    }
    for toolbox in &mut out.toolboxes {
        plain(&mut toolbox.name);
    }
    for menu in &mut out.shortcut_menus {
        plain(&mut menu.alias);
        // Its own alias alone: known by it.
        if matches!(menu.aliases.as_slice(), [one] if one.eq_ignore_ascii_case(&menu.alias)) {
            menu.aliases.clear();
        }
    }
    for toolbar in &mut out.toolbars {
        plain(&mut toolbar.uid);
        for item in &mut toolbar.items {
            if let ToolbarItem::Flyout(flyout) = item {
                plain(&mut flyout.id);
            }
        }
    }
    out
}

/// The resolved switch list: the user's own when it has one, else the main
/// file's followed by the partial files' workspaces, each file's after a
/// separator. When the user's list leaves out workspaces of a partial
/// file, all of that file's come together at its end, after a separator;
/// any other workspace no list names
/// after the one before it; a name without a workspace is dropped.
fn switch_list(
    main: &CuiFile,
    partials: &[CuiFile],
    user_list: Option<&Vec<crate::ui::cui::WsListEntry>>,
    out: &CuiFile,
) -> Vec<crate::ui::cui::WsListEntry> {
    let mut list = match user_list {
        Some(list) => list.clone(),
        None => {
            let mut list = main.switch_list();
            for partial in partials {
                let own = shown_list(partial, out);
                if !own.is_empty() {
                    list.push(crate::ui::cui::WsListEntry::separator());
                    list.extend(own);
                }
            }
            list
        }
    };
    list.retain(|e| e.is_separator() || out.workspace(&e.name).is_some());
    let mut seen: Vec<String> = Vec::new();
    list.retain(|e| {
        if e.is_separator() {
            return true;
        }
        let key = e.name.to_lowercase();
        let first = !seen.contains(&key);
        seen.push(key);
        first
    });
    // A partial file with workspaces the list does not name (just loaded,
    // or again): all of its own go together at the end.
    if user_list.is_some() {
        for partial in partials {
            let mut own = shown_list(partial, out);
            own.retain(|e| !e.is_separator() && out.workspace(&e.name).is_some());
            let same = |a: &crate::ui::cui::WsListEntry, b: &crate::ui::cui::WsListEntry| {
                !a.is_separator() && a.name.eq_ignore_ascii_case(&b.name)
            };
            if own.iter().all(|e| list.iter().any(|l| same(l, e))) {
                continue;
            }
            // Shown or hidden as the list has them.
            for entry in &mut own {
                if let Some(at) = list.iter().position(|l| same(l, entry)) {
                    *entry = list.remove(at);
                }
            }
            list.dedup_by(|a, b| a.is_separator() && b.is_separator());
            if list.last().is_some_and(|e| !e.is_separator()) {
                list.push(crate::ui::cui::WsListEntry::separator());
            }
            list.extend(own);
        }
    }
    // One no list names (one that came later): after the workspace before
    // it in file order, else at the end.
    for (i, workspace) in out.workspaces.iter().enumerate() {
        let at = |list: &[crate::ui::cui::WsListEntry], name: &str| {
            list.iter()
                .position(|e| !e.is_separator() && e.name.eq_ignore_ascii_case(name))
        };
        if at(&list, &workspace.name).is_some() {
            continue;
        }
        let place = out.workspaces[..i]
            .iter()
            .rev()
            .find_map(|before| at(&list, &before.name))
            .map_or(list.len(), |p| p + 1);
        list.insert(
            place,
            crate::ui::cui::WsListEntry::workspace(workspace.name.clone()),
        );
    }
    list
}

fn has(ids: &[String], id: &str) -> bool {
    ids.iter().any(|known| known.eq_ignore_ascii_case(id))
}

/// The user's toolboxes over those below: a removed one goes, a renamed
/// one takes its new name (its commands too), an order given replaces the
/// one below, and a toolbox of the user's own comes after the main file's.
fn user_toolboxes(out: &mut CuiFile, user: &[super::Toolbox], partials: &[CuiFile]) {
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    for mine in user {
        let below = if mine.was.trim().is_empty() {
            &mine.name
        } else {
            &mine.was
        };
        let at = out.toolboxes.iter().position(|t| same(&t.name, below));
        if mine.deleted {
            if let Some(at) = at {
                out.toolboxes.remove(at);
            }
            continue;
        }
        match at {
            Some(at) => {
                if !same(below, &mine.name) {
                    for command in &mut out.commands {
                        if same(&command.group, below) {
                            command.group = mine.name.trim().to_string();
                        }
                    }
                }
                let toolbox = &mut out.toolboxes[at];
                toolbox.name = mine.name.trim().to_string();
                if !mine.order.is_empty() {
                    toolbox.order = mine.order.clone();
                }
            }
            None => {
                let place = out
                    .toolboxes
                    .iter()
                    .rposition(|t| owner(partials, &t.name).is_none())
                    .map_or(0, |p| p + 1);
                let mut toolbox = mine.clone();
                toolbox.name = toolbox.name.trim().to_string();
                out.toolboxes.insert(place, toolbox);
            }
        }
    }
    for toolbox in &mut out.toolboxes {
        toolbox.was.clear();
        toolbox.deleted = false;
    }
}

/// A workspace of the main or the user's file that shows every menu shows
/// those of OCS and the user's own: with a partial file loaded it lists
/// them, so the partial's menus stay with the partial's workspaces. One of
/// a partial file shows that file's menus alone, or those of OCS when the
/// file has none.
fn own_menus_for_all(out: &mut CuiFile, partials: &[CuiFile]) {
    if partials.is_empty() {
        return;
    }
    let theirs: Vec<(String, &str)> = partials
        .iter()
        .flat_map(|p| {
            p.workspaces
                .iter()
                .map(|w| (keyed(w.clone()).id, p.group.as_str()))
        })
        .collect();
    let ours = own_menus(out, partials);
    // The last file loaded with a workspace of that id is the one in effect.
    let own = |id: &str| -> Vec<super::WsRef> {
        let Some((_, group)) = theirs
            .iter()
            .rev()
            .find(|(w, _)| w.eq_ignore_ascii_case(id))
        else {
            return Vec::new();
        };
        out.menus
            .iter()
            .filter(|m| without_group(group, &m.alias).is_some())
            .map(|m| super::WsRef::new(m.alias.clone()))
            .collect()
    };
    let lists: Vec<Vec<super::WsRef>> = out.workspaces.iter().map(|w| own(&w.id)).collect();
    for (workspace, own) in out.workspaces.iter_mut().zip(lists) {
        if workspace.menus.is_none() {
            workspace.menus = Some(if own.is_empty() { ours.clone() } else { own });
        }
    }
}

/// A workspace that lists its menus or ribbon tabs gets those that came
/// after the list was written (not among what it knew of), each after the
/// one before it. A menu a shipped workspace leaves out (Model in the 2D
/// ones) stays out of it, also when the user's copy is from before it. A
/// partial file's workspace shows what it lists, also in the user's copy:
/// nothing of OCS's or the user's joins it.
fn add_newer_entries(out: &mut CuiFile, main: &CuiFile, partials: &[CuiFile]) {
    use crate::ui::ribbon::native;
    let same_id = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    // A partial file's menus and tabs are its own workspaces' business.
    let theirs: Vec<String> = partials
        .iter()
        .flat_map(|p| {
            p.menus
                .iter()
                .map(|m| &m.alias)
                .chain(p.ribbon_tabs.iter().map(|t| &t.alias))
                .map(|alias| group_alias(&p.group, alias))
        })
        .collect();
    let ours = |alias: &String| !has(&theirs, alias);
    let menus: Vec<String> = out
        .menus
        .iter()
        .map(|m| m.alias.clone())
        .filter(ours)
        .collect();
    let tabs: Vec<String> = out
        .shipped_tabs
        .iter()
        .cloned()
        .chain(out.ribbon_tabs.iter().map(|t| t.alias.clone()))
        .filter(ours)
        .collect();
    for workspace in &mut out.workspaces {
        if workspace_owner(partials, &workspace.id).is_some() {
            continue;
        }
        let shipped = main
            .workspaces
            .iter()
            .find(|w| same_id(&w.id, &workspace.id));
        if let Some(list) = workspace.menus.as_mut() {
            let shipped = shipped.and_then(|w| w.menus.as_ref());
            let as_shipped = shipped.is_some_and(|s| *s == *list);
            let mut known = workspace.known_menus.clone();
            if as_shipped || !known.is_empty() {
                let left_out = |alias: &String| {
                    shipped.is_some_and(|s| !s.iter().any(|r| same_id(&r.id, alias)))
                };
                let all = main.menus.iter().map(|m| &m.alias);
                known.extend(all.filter(|a| as_shipped || left_out(a)).cloned());
            }
            add_newer(list, &menus, &known);
        }
        if let Some(list) = workspace.ribbon_tabs.as_mut() {
            // A tab a shipped workspace leaves out stays out of it, and the
            // Home tabs of other workspaces out of the user's own.
            let shipped = shipped.and_then(|w| w.ribbon_tabs.as_ref());
            let mut known = workspace.known_tabs.clone();
            if !known.is_empty() {
                let left_out = |id: &&String| match shipped {
                    Some(s) => {
                        let alias = native::tab_alias(id);
                        let of_ocs = main.ribbon_tab(id).or(main.ribbon_tab(&alias));
                        of_ocs.is_some_and(|tab| !s.iter().any(|r| same_id(&r.id, &tab.alias)))
                    }
                    None => native::is_workspace_tab(id),
                };
                known.extend(tabs.iter().filter(left_out).cloned());
            }
            add_newer(list, &tabs, &known);
        }
    }
}

/// A workspace that lists its ribbon tabs shows those of the plugins too,
/// after its own: no file lists them. One the user took out of the list
/// (the workspace knew of it) stays out.
fn add_plugin_tabs(out: &mut CuiFile, main: &CuiFile) {
    let shipped = |id: &str| {
        let alias = crate::ui::ribbon::native::tab_alias(id);
        main.ribbon_tab(&alias).is_some()
    };
    let plugins: Vec<&String> = out.shipped_tabs.iter().filter(|id| !shipped(id)).collect();
    for workspace in &mut out.workspaces {
        let Some(list) = workspace.ribbon_tabs.as_mut() else {
            continue;
        };
        for id in &plugins {
            let listed = list.iter().any(|tab| tab.id.eq_ignore_ascii_case(id));
            if !listed && !has(&workspace.known_tabs, id) {
                list.push(super::WsRef::new((*id).clone()));
            }
        }
    }
}

/// The toolbars, ribbon panels and tabs the user took out go, and with them
/// what stands for them elsewhere: a toolbar's flyout buttons and places, a
/// panel on its tabs, a tab in the workspaces and the states. The files keep
/// those, so one put back is where it was.
fn take_out_deleted(out: &mut CuiFile) {
    let toolbars: Vec<String> = (out.toolbars.iter().filter(|t| t.deleted))
        .map(|t| t.alias.clone())
        .collect();
    let panels: Vec<String> = (out.ribbon_panels.iter().filter(|p| p.deleted))
        .map(|p| p.alias.clone())
        .collect();
    let tabs: Vec<String> = (out.ribbon_tabs.iter().filter(|t| t.deleted))
        .map(|t| t.alias.clone())
        .collect();
    if !toolbars.is_empty() {
        out.toolbars.retain(|t| !t.deleted);
        let gone = |item: &ToolbarItem| matches!(item, ToolbarItem::Flyout(f) if has(&toolbars, &f.target));
        for toolbar in &mut out.toolbars {
            toolbar.items.retain(|item| !gone(item));
        }
        if let Some(qat) = &mut out.qat {
            qat.items.retain(|item| !gone(item));
        }
        for workspace in &mut out.workspaces {
            workspace.toolbars.retain(|t| !has(&toolbars, &t.alias));
        }
    }
    if !panels.is_empty() {
        out.ribbon_panels.retain(|p| !p.deleted);
        for tab in &mut out.ribbon_tabs {
            tab.panels.retain(|p| !has(&panels, p));
        }
    }
    if !tabs.is_empty() {
        out.ribbon_tabs.retain(|t| !t.deleted);
        // A list may name a tab of OCS by its module too.
        let gone =
            |id: &str| has(&tabs, id) || has(&tabs, &crate::ui::ribbon::native::tab_alias(id));
        for list in out.workspaces.iter_mut().flat_map(|w| &mut w.ribbon_tabs) {
            list.retain(|t| !gone(&t.id));
        }
        for rule in &mut out.tab_rules {
            rule.tabs.retain(|t| !gone(t));
        }
    }
}

type TabLists = Vec<(String, Vec<super::WsRef>)>;

/// The ribbon tabs each workspace of `main` lists, by its id.
fn shipped_lists(main: &CuiFile) -> TabLists {
    main.workspaces
        .iter()
        .filter_map(|w| Some((w.uid().to_string(), w.ribbon_tabs.clone()?)))
        .collect()
}

fn list_of<'a>(workspace: &super::Workspace, lists: &'a TabLists) -> Option<&'a [super::WsRef]> {
    lists
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(workspace.uid()))
        .map(|(_, list)| list.as_slice())
}

/// Whether `id` is a tab of OCS: one of `main.cui`, by its id there or its
/// module's.
fn of_ocs(id: &str) -> bool {
    let main = super::main_cui();
    main.ribbon_tab(id).is_some()
        || main
            .ribbon_tab(&crate::ui::ribbon::native::tab_alias(id))
            .is_some()
}

/// Whether the tabs of OCS in `workspace`'s list are those it comes with,
/// as they come. Tabs of the user, a plugin or a partial file do not count.
pub(super) fn has_shipped_list(workspace: &super::Workspace, lists: &TabLists) -> bool {
    let (Some(list), Some(shipped)) = (&workspace.ribbon_tabs, list_of(workspace, lists)) else {
        return false;
    };
    let theirs: Vec<_> = list.iter().filter(|tab| of_ocs(&tab.id)).collect();
    theirs.len() == shipped.len()
        && theirs.iter().zip(shipped).all(|(a, b)| {
            a.id.eq_ignore_ascii_case(&b.id) && a.display == b.display && a.panels == b.panels
        })
}

/// A workspace whose tabs the user left as they came gets the ones it comes
/// with now. The other tabs in its list stay after the tab they followed.
fn follow_shipped_list(workspace: &mut super::Workspace, lists: &TabLists) {
    if !workspace.follows_tabs {
        return;
    }
    let Some(shipped) = list_of(workspace, lists).map(<[_]>::to_vec) else {
        return;
    };
    let Some(old) = workspace.ribbon_tabs.as_mut() else {
        return;
    };
    let before = std::mem::replace(old, shipped);
    for (i, tab) in before.iter().enumerate() {
        if of_ocs(&tab.id) {
            continue;
        }
        let place = before[..i]
            .iter()
            .rev()
            .find_map(|b| old.iter().position(|n| n.id.eq_ignore_ascii_case(&b.id)))
            .map_or(0, |at| at + 1);
        old.insert(place, tab.clone());
    }
}

/// Add to `list` each of `all` it does not name and `known` does not hold,
/// after the entry before it in `all`. Nothing when `known` is empty.
fn add_newer(list: &mut Vec<crate::ui::cui::WsRef>, all: &[String], known: &[String]) {
    if known.is_empty() {
        return;
    }
    for (i, id) in all.iter().enumerate() {
        let at = |list: &[crate::ui::cui::WsRef], id: &str| {
            list.iter().position(|r| r.id.eq_ignore_ascii_case(id))
        };
        if at(list, id).is_some() || has(known, id) {
            continue;
        }
        let place = all[..i]
            .iter()
            .rev()
            .find_map(|before| at(list, before))
            .map_or(0, |p| p + 1);
        list.insert(place, crate::ui::cui::WsRef::new(id.clone()));
    }
}
