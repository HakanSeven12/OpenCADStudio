//! What another customization file holds, and copying the picked parts of it
//! into the user's own: with what they use, and under new names where the
//! user keeps their own of the same name.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::changes::{self, Kind, Part};
use super::edit_workspace::edit_list;
use super::ids::{self, IdKind};
use super::merge::{put, same_key, Cui};
use super::rename::{menu_ids, renamed, Renames};
use super::ribbon::{ContextRule, MY_TOOLS};
use super::share::{self, Shared};
use super::{
    command, main_cui, mouse, object_props, xml, CuiFile, Menu, ToolbarItem, WsListEntry, WsRef,
};

/// A row of the list to pick from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Item {
    Part(Part),
    /// All keyboard shortcuts of the file.
    Shortcuts,
    /// All command aliases of the file.
    Aliases,
}

/// How what a row stands for compares with what is here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    New,
    Same,
    /// Here too, but not the same.
    Differs,
}

/// What to do with a picked item that differs from the one here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    Replace,
    /// The user's own stays; the file's comes in under a new name, or not
    /// at all where there can be only one.
    KeepBoth,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub item: Item,
    pub title: String,
    pub kind: Kind,
    pub state: State,
    /// How many there are, for the shortcuts and the aliases.
    pub count: usize,
}

/// What is here now: what the file is compared with.
pub struct Mine<'a> {
    pub user: &'a CuiFile,
    pub resolved: &'a CuiFile,
    /// See [`Shared::aliases`] and [`Shared::keys`].
    pub aliases: &'a BTreeMap<String, String>,
    pub keys: &'a BTreeMap<String, String>,
}

/// A customization file read to import from.
#[derive(Clone, Debug, PartialEq)]
pub struct Incoming {
    /// Its commands and elements (whole tools taken into the command list).
    pub file: CuiFile,
    /// What an exported file holds beside them; empty for another file.
    pub shared: Shared,
    /// Exported by OCS: it holds the user's changes only, so only their own
    /// customizations can clash with it.
    pub exported: bool,
    /// What differs from the customization file that comes with OCS.
    found: Vec<(Part, String, Kind)>,
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// The workspaces, by the names they have here.
    pub workspaces: Vec<String>,
    /// How many elements came in, those the picked ones use included.
    pub count: usize,
    /// Pictures that could not be kept.
    pub lost_pictures: usize,
    /// The properties of objects the file shows that OCS does not have.
    pub unknown_properties: usize,
}

impl Incoming {
    pub fn new(mut file: CuiFile) -> Incoming {
        let shared = share::unpack(&mut file);
        let exported = shared.is_some();
        Incoming::of(file, shared.unwrap_or_default(), exported)
    }

    pub(super) fn of(mut file: CuiFile, shared: Shared, exported: bool) -> Incoming {
        if !exported {
            mouse::only_usable(&mut file, main_cui());
        }
        let cui = Cui::new(main_cui().clone(), Vec::new(), file);
        let mut found: Vec<(Part, String, Kind)> = Vec::new();
        for change in changes::changes(&cui) {
            // The switch list is one row, whatever changed in it.
            let part = match change.part {
                Part::Child(parent, _) => *parent,
                // The properties shown are one row, for the kinds in the file.
                Part::ObjectProps(_) => Part::ObjectProps(object_props::ALL.to_string()),
                part => part,
            };
            if matches!(part, Part::ObjectProps(_)) {
                if !found.iter().any(|(p, ..)| *p == part) {
                    let title = crate::tr!("cui", "props-of-objects");
                    found.push((part, title, change.kind));
                }
                continue;
            }
            // Another program's list only orders its own workspaces.
            if part == Part::SwitchList && (!exported || found.iter().any(|(p, ..)| *p == part)) {
                continue;
            }
            let title = if part == Part::SwitchList {
                crate::tr!("cui", "ws-order")
            } else {
                change.title
            };
            found.push((part, title, change.kind));
        }
        let mut file = cui.user().clone();
        // Another program's workspace that shows every menu shows those of
        // its own file, not the ones of OCS.
        if !exported && !file.menus.is_empty() {
            let all: Vec<WsRef> = file
                .menus
                .iter()
                .map(|m| WsRef::new(m.alias.clone()))
                .collect();
            for workspace in &mut file.workspaces {
                workspace.menus.get_or_insert_with(|| all.clone());
            }
        }
        Incoming {
            file,
            shared,
            exported,
            found,
        }
    }

    /// What can be picked, in the order of "Manage your customizations";
    /// the shortcuts and the aliases are one row each.
    pub fn entries(&self, mine: &Mine) -> Vec<Entry> {
        let known = Known::new(mine.resolved);
        let mut keys = Vec::new();
        let mut out = Vec::new();
        for (part, title, kind) in &self.found {
            if let Part::Keys(id) = part {
                keys.push(id);
                continue;
            }
            out.push(Entry {
                state: self.state(part, mine.user, mine.resolved, &known),
                item: Item::Part(part.clone()),
                title: title.clone(),
                kind: *kind,
                count: 1,
            });
        }
        let count = keys.len() + self.shared.keys.len();
        if count > 0 {
            let states = keys
                .into_iter()
                .map(|id| self.keys_state(id, mine.user, mine.resolved))
                .chain([own_state(&self.shared.keys, mine.keys)]);
            out.push(Entry {
                item: Item::Shortcuts,
                title: String::new(),
                kind: Kind::Added,
                state: all(states),
                count,
            });
        }
        if !self.shared.aliases.is_empty() {
            out.push(Entry {
                item: Item::Aliases,
                title: String::new(),
                kind: Kind::Added,
                state: own_state(&self.shared.aliases, mine.aliases),
                count: self.shared.aliases.len(),
            });
        }
        out
    }

    /// The groups of the partial files the exported customization was made
    /// with that `loaded` lacks.
    pub fn missing_partials(&self, loaded: &[CuiFile]) -> Vec<String> {
        let here = |group: &str| loaded.iter().any(|p| p.group.eq_ignore_ascii_case(group));
        self.shared
            .partials
            .iter()
            .filter(|group| !here(group))
            .cloned()
            .collect()
    }

    /// How `part` of the file compares with what is here.
    fn state(&self, part: &Part, user: &CuiFile, resolved: &CuiFile, known: &Known) -> State {
        // The list of commands is long: they are looked up, not searched.
        if let Part::Command(id) = part {
            let theirs = self.file.command(id);
            let own = user.command(id);
            let here = known.commands.get(&id.to_ascii_lowercase());
            let here = here.map(|at| &resolved.commands[*at]);
            let same = theirs == here || theirs == own;
            return self.compared(same, own.is_some(), here.is_some());
        }
        if matches!(part, Part::ObjectProps(_)) {
            let lists = &self.file.object_props;
            let same = object_props::incoming(resolved, lists, self.exported)
                .iter()
                .all(|p| {
                    resolved
                        .object_props(&p.kind)
                        .is_some_and(|h| h.shows_as(p))
                });
            let own = lists.iter().any(|p| user.object_props(&p.kind).is_some());
            return self.compared(same, own, !resolved.object_props.is_empty());
        }
        let theirs = text_of(part, &self.file);
        let (own, here) = (text_of(part, user), text_of(part, resolved));
        let same = theirs == here || theirs == own;
        self.compared(same, own.is_some(), here.is_some())
    }

    fn keys_state(&self, id: &str, user: &CuiFile, resolved: &CuiFile) -> State {
        let here = resolved.keys_of(id);
        let own = user
            .accelerators
            .iter()
            .any(|a| a.command.eq_ignore_ascii_case(id));
        self.compared(self.file.keys_of(id) == here, own, !here.is_empty())
    }

    /// The state of a part that is the `same` here, that the user has an
    /// `own` one of, or that is `here` in any file. An export holds the
    /// user's own parts: what only OCS has is then no clash.
    fn compared(&self, same: bool, own: bool, here: bool) -> State {
        if same {
            State::Same
        } else if own || (here && !self.exported) {
            State::Differs
        } else {
            State::New
        }
    }

    /// Copy the `ticked` parts into `user` (`resolved`: what is in effect
    /// with it), and what they use that is missing here. The settings' keys
    /// and the aliases are the caller's ([`coming`]).
    pub fn apply(
        &self,
        user: &mut CuiFile,
        resolved: &CuiFile,
        ticked: &BTreeSet<Item>,
        clash: Clash,
    ) -> Summary {
        let known = Known::new(resolved);
        let mut taken = self.take(user, resolved, &known, ticked, clash);
        taken.file = renamed(&taken.file, &taken.renames);
        let mut summary = Summary {
            count: taken.count,
            lost_pictures: share::store_pictures(&mut taken.file, &self.shared.pictures),
            ..Summary::default()
        };
        // A list that does not say what it knows of would be read as every
        // menu there is.
        for workspace in &mut taken.file.workspaces {
            if let (Some(menus), true) = (&workspace.menus, workspace.known_menus.is_empty()) {
                workspace.known_menus = menus.iter().map(|m| m.id.clone()).collect();
            }
        }
        // Written and read, as the user's file is at the next start: the
        // places get IDs that go with their new names.
        let object_props = std::mem::take(&mut taken.file.object_props);
        if let Ok(read) = xml::read(&xml::write(&taken.file)) {
            taken.file = read;
        }
        // Not these: OCS's form does not have what the file was silent about.
        taken.file.object_props = object_props;
        let had_list = user.workspace_list.is_some();
        if ticked.contains(&Item::Shortcuts) {
            self.take_keys(user, resolved, &taken, clash);
        }
        let file = std::mem::take(&mut taken.file);
        for def in file.commands {
            put(&mut user.commands, def, |c| &c.id);
        }
        for toolbar in file.toolbars {
            put(&mut user.toolbars, toolbar, |t| &t.alias);
        }
        for menu in file.menus {
            put(&mut user.menus, menu, |m| &m.alias);
        }
        for menu in file.shortcut_menus {
            put(&mut user.shortcut_menus, menu, |m| &m.alias);
        }
        for panel in file.ribbon_panels {
            put(&mut user.ribbon_panels, panel, |p| &p.alias);
        }
        for mut tab in file.ribbon_tabs {
            // My Tools takes both files' panels: there is one.
            if clash == Clash::KeepBoth && tab.alias.eq_ignore_ascii_case(MY_TOOLS) {
                let mine = resolved.ribbon_tab(MY_TOOLS);
                let mut panels = mine.map(|t| t.panels.clone()).unwrap_or_default();
                panels.retain(|p| !tab.panels.iter().any(|t| t.eq_ignore_ascii_case(p)));
                panels.append(&mut tab.panels);
                tab.panels = panels;
            }
            put(&mut user.ribbon_tabs, tab, |t| &t.alias);
        }
        for toolbox in file.toolboxes {
            put(&mut user.toolboxes, toolbox, |t| &t.name);
        }
        for rule in file.tab_rules {
            user.tab_rules.retain(|r| r.rule != rule.rule);
            user.tab_rules.push(rule);
        }
        for lisp in file.lisp_files {
            put(&mut user.lisp_files, lisp, |f| &f.path);
        }
        if file.qat.is_some() {
            user.qat = file.qat;
        }
        for action in file.double_clicks {
            mouse::put_double_click(&mut user.double_clicks, action);
        }
        for group in file.mouse_buttons {
            for (button, slot) in group.slots.into_iter().enumerate() {
                if !slot.inherit {
                    mouse::set_slot(&mut user.mouse_buttons, &group.alias, button, slot);
                }
            }
        }
        if !file.object_props.is_empty() {
            summary.unknown_properties = object_props::unknown(&file.object_props);
            let lists = object_props::incoming(resolved, &file.object_props, self.exported);
            object_props::take(user, resolved, main_cui(), lists);
        }
        self.put_workspaces(user, resolved, file.workspaces, &mut summary);
        if ticked.contains(&Item::Part(Part::SwitchList)) && (!had_list || clash == Clash::Replace)
        {
            self.put_switch_list(user);
        }
        summary
    }

    /// The picked elements and those they use, as the file has them, with
    /// the new names of the ones that come in beside the user's own.
    fn take(
        &self,
        user: &CuiFile,
        resolved: &CuiFile,
        known: &Known,
        ticked: &BTreeSet<Item>,
        clash: Clash,
    ) -> Taken {
        let mut taken = Taken::default();
        let mut ones: Vec<(usize, CuiFile)> = Vec::new();
        let mut queue: Vec<(Part, bool)> = ticked
            .iter()
            .filter_map(|item| match item {
                Item::Part(part) => Some((part.clone(), true)),
                _ => None,
            })
            .rev()
            .collect();
        // The picked ones first: what another uses may be one of them.
        let mut seen: HashSet<Part> = queue.iter().map(|(part, _)| part.clone()).collect();
        let mut differing = HashMap::new();
        while let Some((part, picked)) = queue.pop() {
            let Some(mut one) = only(&part, &self.file) else {
                continue;
            };
            let mut state = self.state(&part, user, resolved, known);
            if state == State::Same
                && clash == Clash::KeepBoth
                && self.differs_inside(&part, user, resolved, known, &mut differing)
            {
                state = State::Differs;
            }
            let copy = match state {
                State::Same => continue,
                State::New if picked || !here(&part, resolved, known) => false,
                State::Differs if clash == Clash::KeepBoth && can_copy(&part) => true,
                State::Differs if clash == Clash::Replace && picked => false,
                State::Differs if picked && is_my_tools(&part) => false,
                _ => continue,
            };
            let uses = self.uses(&one);
            if copy {
                taken.rename(&mut one, resolved, &self.file, known, picked);
            }
            ones.push((place(&part, &self.file), one));
            for part in uses {
                if seen.insert(part.clone()) {
                    queue.push((part, false));
                }
            }
        }
        // In the order the file has them.
        ones.sort_by_key(|(place, _)| *place);
        taken.count = ones.len();
        for (_, one) in ones {
            taken.add(one);
        }
        taken
    }

    /// Whether something `part` of the file uses is not the same here, at
    /// any depth: written the same, it would still do something else.
    fn differs_inside(
        &self,
        part: &Part,
        user: &CuiFile,
        resolved: &CuiFile,
        known: &Known,
        seen: &mut HashMap<Part, bool>,
    ) -> bool {
        if let Some(answer) = seen.get(part) {
            return *answer;
        }
        // Two toolbars may open each other: the answer so far is no.
        seen.insert(part.clone(), false);
        let uses = only(part, &self.file).map_or_else(Vec::new, |one| self.uses(&one));
        let differs = uses.iter().any(|part| {
            self.state(part, user, resolved, known) == State::Differs
                || self.differs_inside(part, user, resolved, known, seen)
        });
        seen.insert(part.clone(), differs);
        differs
    }

    /// The elements of the file that those in `one` refer to.
    fn uses(&self, one: &CuiFile) -> Vec<Part> {
        let file = &self.file;
        let mut out = Vec::new();
        let command = |id: &str| file.command(id).map(|c| Part::Command(c.id.clone()));
        let toolbar = |alias: &str| file.toolbar(alias).map(|t| Part::Toolbar(t.alias.clone()));
        let panel = |alias: &str| {
            file.ribbon_panel(alias)
                .map(|p| Part::RibbonPanel(p.alias.clone()))
        };
        let tab = |alias: &str| {
            file.ribbon_tab(alias)
                .map(|t| Part::RibbonTab(t.alias.clone()))
        };
        command::for_each_tool(&mut one.clone(), &mut |tool| {
            out.extend(command(&tool.cmd));
        });
        let qat = one.qat.iter().flat_map(|qat| &qat.items);
        for item in one.toolbars.iter().flat_map(|t| &t.items).chain(qat) {
            if let ToolbarItem::Flyout(flyout) = item {
                out.extend(toolbar(&flyout.target));
            }
        }
        for tab in &one.ribbon_tabs {
            out.extend(tab.panels.iter().filter_map(|p| panel(p)));
        }
        for rule in &one.tab_rules {
            out.extend(rule.tabs.iter().filter_map(|t| tab(t)));
        }
        for workspace in &one.workspaces {
            out.extend(workspace.toolbars.iter().filter_map(|t| toolbar(&t.alias)));
            out.extend(
                workspace
                    .menus
                    .iter()
                    .flatten()
                    .filter_map(|m| file.menu(&m.id).map(|m| Part::Menu(m.alias.clone()))),
            );
            for shown in workspace.ribbon_tabs.iter().flatten() {
                out.extend(tab(&shown.id));
                out.extend(shown.panels.iter().filter_map(|p| panel(&p.id)));
            }
            out.extend(workspace.on_switch.iter().filter_map(|id| command(id)));
        }
        out.extend(one.double_clicks.iter().filter_map(|d| command(&d.command)));
        let slots = one.mouse_buttons.iter().flat_map(|g| &g.slots);
        out.extend(slots.filter_map(|slot| command(&slot.command)));
        out
    }

    /// The file's keyboard shortcuts, for commands that are here after the
    /// import. Beside the user's own, a key already in use stays as it is.
    fn take_keys(&self, user: &mut CuiFile, resolved: &CuiFile, taken: &Taken, clash: Clash) {
        for (part, ..) in &self.found {
            let Part::Keys(was) = part else {
                continue;
            };
            let state = self.keys_state(was, user, resolved);
            let copied = taken.renames.commands.get(&was.to_ascii_lowercase());
            let id = copied.unwrap_or(was);
            let comes = taken.file.command(id).is_some();
            if !(comes || resolved.command(id).is_some())
                || (state == State::Differs && clash == Clash::KeepBoth && copied.is_none())
            {
                continue;
            }
            let mut keys: Vec<super::Accelerator> = self
                .file
                .accelerators
                .iter()
                .filter(|a| a.command.eq_ignore_ascii_case(was))
                .map(|a| super::Accelerator {
                    key: a.key.clone(),
                    command: id.clone(),
                })
                .collect();
            if clash == Clash::KeepBoth {
                keys.retain(|a| {
                    a.key.is_empty()
                        || !resolved.accelerators.iter().any(|have| {
                            same_key(&have.key, &a.key) && !have.command.eq_ignore_ascii_case(id)
                        })
                });
            }
            if keys.is_empty() {
                continue;
            }
            user.accelerators.retain(|have| {
                !have.command.eq_ignore_ascii_case(id)
                    && !keys
                        .iter()
                        .any(|a| !a.key.is_empty() && same_key(&a.key, &have.key))
            });
            user.accelerators.append(&mut keys);
        }
    }

    /// Put `workspaces` in the user's file and its switch list; one that
    /// replaces another keeps that one's ID and whether it is the default.
    fn put_workspaces(
        &self,
        user: &mut CuiFile,
        resolved: &CuiFile,
        workspaces: Vec<super::Workspace>,
        summary: &mut Summary,
    ) {
        if workspaces.is_empty() {
            return;
        }
        let mut after = resolved.clone();
        after.menus.extend(user.menus.iter().cloned());
        after.ribbon_tabs.extend(user.ribbon_tabs.iter().cloned());
        for mut workspace in workspaces {
            workspace.default &= self.exported;
            let old = resolved
                .workspace(&workspace.name)
                .or_else(|| resolved.workspace_by_id(workspace.uid()));
            if let Some(old) = old {
                workspace.id = old.id.clone();
                workspace.default |= old.default;
                user.workspaces.retain(|w| {
                    !w.name.eq_ignore_ascii_case(&old.name)
                        && !w.uid().eq_ignore_ascii_case(&old.id)
                });
            } else if workspace.id.trim().is_empty() {
                workspace.id = ids::new_id(IdKind::Workspace, &workspace.name, |id| {
                    resolved.workspace_by_id(id).is_some() || user.workspace_by_id(id).is_some()
                });
            }
            // An exported one knows what there was when it was made: a menu
            // or tab OCS got since is added to it.
            if !self.exported {
                super::edit::stamp_known(&mut workspace, &after);
            }
            summary.workspaces.push(workspace.name.clone());
            user.workspaces.push(workspace);
        }
        let added = &summary.workspaces;
        let listed = edit_list(user, resolved, |list| {
            for name in added {
                if !lists(list, name) {
                    list.push(WsListEntry::workspace(name.clone()));
                }
            }
            Ok(())
        });
        debug_assert!(listed.is_ok(), "adding to the switch list cannot fail");
    }

    /// The file's switch list in place of the user's, with the workspaces
    /// of the user's own it does not name at its end.
    fn put_switch_list(&self, user: &mut CuiFile) {
        let Some(mut list) = self.file.workspace_list.clone() else {
            return;
        };
        for workspace in &user.workspaces {
            if !lists(&list, &workspace.name) {
                list.push(WsListEntry::workspace(workspace.name.clone()));
            }
        }
        user.workspace_list = Some(list);
        user.workspace_known = self.file.workspace_known.clone();
    }
}

/// Those of `theirs` (the keys or aliases of [`Shared`]) that come in: with
/// [`Clash::KeepBoth`] the ones in `own`, the user's own, stay as they are.
pub fn coming(
    theirs: &BTreeMap<String, String>,
    own: &BTreeMap<String, String>,
    clash: Clash,
) -> BTreeMap<String, String> {
    theirs
        .iter()
        .filter(|(name, _)| clash == Clash::Replace || !own.contains_key(*name))
        .map(|(name, command)| (name.clone(), command.clone()))
        .collect()
}

/// What comes in.
#[derive(Default)]
struct Taken {
    file: CuiFile,
    renames: Renames,
    count: usize,
}

impl Taken {
    fn add(&mut self, mut one: CuiFile) {
        let file = &mut self.file;
        file.commands.append(&mut one.commands);
        file.toolboxes.append(&mut one.toolboxes);
        file.toolbars.append(&mut one.toolbars);
        file.menus.append(&mut one.menus);
        file.shortcut_menus.append(&mut one.shortcut_menus);
        file.ribbon_panels.append(&mut one.ribbon_panels);
        file.ribbon_tabs.append(&mut one.ribbon_tabs);
        file.workspaces.append(&mut one.workspaces);
        file.lisp_files.append(&mut one.lisp_files);
        file.tab_rules.append(&mut one.tab_rules);
        mouse::lay_over(file, one.double_clicks, one.mouse_buttons);
        object_props::lay_over(file, one.object_props);
        if one.qat.is_some() {
            file.qat = one.qat;
        }
    }

    /// Give the element in `one` a name nothing in `resolved` or `file` has.
    /// A picked one gets a title of its own too, to tell the two apart.
    fn rename(
        &mut self,
        one: &mut CuiFile,
        resolved: &CuiFile,
        file: &CuiFile,
        known: &Known,
        picked: bool,
    ) {
        let lower = |text: &str| text.to_ascii_lowercase();
        let renames = &mut self.renames;
        let title = |title: &str, taken: &dyn Fn(&str) -> bool| {
            if picked {
                ids::numbered(title.trim(), "-", taken)
            } else {
                title.to_string()
            }
        };
        let is = |a: &str, b: &str| a.replace('&', "").eq_ignore_ascii_case(&b.replace('&', ""));
        for def in &mut one.commands {
            let new = ids::numbered(&def.id, "_", |id| {
                known.commands.contains_key(&lower(id))
                    || file.command(id).is_some()
                    || renames.commands.values().any(|n| is(n, id))
            });
            // Typed, its name runs the user's own.
            if resolved
                .commands
                .iter()
                .any(|c| c.cli.eq_ignore_ascii_case(&def.cli))
            {
                def.cli.clear();
            }
            renames.commands.insert(lower(&def.id), new);
        }
        for toolbar in &mut one.toolbars {
            let uid = ids::new_id(IdKind::Toolbar, &toolbar.title, |id| {
                let alias = ids::toolbar_alias(id);
                let has = |f: &CuiFile| f.toolbar(id).is_some() || f.toolbar(&alias).is_some();
                has(resolved) || has(file) || renames.toolbars.values().any(|n| is(n, &alias))
            });
            renames
                .toolbars
                .insert(lower(&toolbar.alias), ids::toolbar_alias(&uid));
            toolbar.uid = uid;
            toolbar.title = title(&toolbar.title, &|t| {
                resolved.toolbars.iter().any(|have| is(&have.title, t))
            });
        }
        for menu in &mut one.menus {
            rename_menu(menu, resolved, file, renames);
            menu.title = title(&menu.title, &|t| {
                resolved.menus.iter().any(|have| is(&have.title, t))
            });
        }
        // A right-click menu is not referred to: a copy shows for the same
        // aliases, after the user's own.
        for menu in &mut one.shortcut_menus {
            menu.aliases = menu.answers().into_iter().map(String::from).collect();
            menu.alias = ids::new_id(IdKind::ShortcutMenu, &menu.title, |id| {
                [resolved, file, &self.file]
                    .iter()
                    .any(|f| f.shortcut_menu(id).is_some())
            });
            menu.title = title(&menu.title, &|t| {
                resolved
                    .shortcut_menus
                    .iter()
                    .any(|have| is(&have.title, t))
            });
        }
        for panel in &mut one.ribbon_panels {
            let new = ids::new_id(IdKind::RibbonPanel, &panel.title, |id| {
                resolved.ribbon_panel(id).is_some()
                    || file.ribbon_panel(id).is_some()
                    || renames.ribbon_panels.values().any(|n| is(n, id))
            });
            renames.ribbon_panels.insert(lower(&panel.alias), new);
            panel.title = title(&panel.title, &|t| {
                resolved.ribbon_panels.iter().any(|have| is(&have.title, t))
            });
        }
        for tab in &mut one.ribbon_tabs {
            let new = ids::new_id(IdKind::RibbonTab, &tab.title, |id| {
                resolved.ribbon_tab(id).is_some()
                    || file.ribbon_tab(id).is_some()
                    || renames.ribbon_tabs.values().any(|n| is(n, id))
            });
            renames.ribbon_tabs.insert(lower(&tab.alias), new);
            tab.title = title(&tab.title, &|t| {
                resolved.ribbon_tabs.iter().any(|have| is(&have.title, t))
            });
        }
        for workspace in &mut one.workspaces {
            workspace.name = ids::numbered(workspace.name.trim(), "-", |name| {
                [resolved, file, &self.file]
                    .iter()
                    .any(|f| f.workspace(name).is_some())
            });
            workspace.id = ids::new_id(IdKind::Workspace, &workspace.name, |id| {
                [resolved, file, &self.file]
                    .iter()
                    .any(|f| f.workspace_by_id(id).is_some())
            });
        }
    }
}

/// New names for `menu` and the menus in it.
fn rename_menu(menu: &Menu, resolved: &CuiFile, file: &CuiFile, renames: &mut Renames) {
    let has = |f: &CuiFile, id: &str| f.menus.iter().any(|m| super::edit::has_menu(m, id));
    let mut names = Vec::new();
    menu_ids(menu, &mut names);
    for (alias, title) in names {
        let new = ids::new_id(IdKind::Menu, &title.replace('&', ""), |id| {
            has(resolved, id)
                || has(file, id)
                || renames.menus.values().any(|n| n.eq_ignore_ascii_case(id))
        });
        renames.menus.insert(alias.to_ascii_lowercase(), new);
    }
}

/// The commands in effect by ID, lower case: there are thousands.
struct Known {
    commands: HashMap<String, usize>,
}

impl Known {
    fn new(resolved: &CuiFile) -> Known {
        Known {
            commands: resolved
                .commands
                .iter()
                .enumerate()
                .map(|(at, c)| (c.id.to_ascii_lowercase(), at))
                .collect(),
        }
    }
}

/// Whether `resolved` has `part`, the same or not.
fn here(part: &Part, resolved: &CuiFile, known: &Known) -> bool {
    match part {
        Part::Command(id) => known.commands.contains_key(&id.to_ascii_lowercase()),
        part => only(part, resolved).is_some(),
    }
}

/// The My Tools tab: another file's panels join the user's on it.
fn is_my_tools(part: &Part) -> bool {
    matches!(part, Part::RibbonTab(alias) if alias.eq_ignore_ascii_case(MY_TOOLS))
}

/// Whether a second one of `part` can stand beside the user's own.
fn can_copy(part: &Part) -> bool {
    !is_my_tools(part)
        && !matches!(
            part,
            Part::Qat
                | Part::TabRule(_)
                | Part::Toolbox(_)
                | Part::SwitchList
                | Part::DoubleClick(_)
                | Part::MouseButton(..)
                | Part::ObjectProps(_)
                | Part::LispFile(_)
        )
}

fn lists(list: &[WsListEntry], name: &str) -> bool {
    list.iter()
        .any(|e| !e.is_separator() && e.name.eq_ignore_ascii_case(name))
}

/// A file with `part` of `file` alone; `None` when it lacks it.
fn only(part: &Part, file: &CuiFile) -> Option<CuiFile> {
    let mut out = CuiFile::default();
    match part {
        Part::Workspace(name) => out.workspaces.push(file.workspace(name)?.clone()),
        Part::Toolbar(alias) => out.toolbars.push(file.toolbar(alias)?.clone()),
        Part::Menu(alias) => out.menus.push(file.menu(alias)?.clone()),
        Part::ShortcutMenu(alias) => out.shortcut_menus.push(
            file.shortcut_menus
                .iter()
                .find(|m| m.alias.eq_ignore_ascii_case(alias))?
                .clone(),
        ),
        Part::RibbonTab(alias) => out.ribbon_tabs.push(file.ribbon_tab(alias)?.clone()),
        Part::RibbonPanel(alias) => out.ribbon_panels.push(file.ribbon_panel(alias)?.clone()),
        Part::TabRule(key) => out
            .tab_rules
            .push(file.tab_rule(&ContextRule::from_key(key))?.clone()),
        Part::Command(id) => out.commands.push(file.command(id)?.clone()),
        Part::Toolbox(name) => out.toolboxes.push(file.toolbox(name)?.clone()),
        Part::Qat => out.qat = Some(file.qat.clone()?),
        Part::SwitchList => out.workspace_list = Some(file.workspace_list.clone()?),
        Part::DoubleClick(kind) => out.double_clicks.push(file.double_click(kind)?.clone()),
        Part::MouseButton(alias, button) => {
            let slot = file.mouse_button(alias, *button)?.clone();
            mouse::set_slot(&mut out.mouse_buttons, alias, *button, slot);
        }
        Part::ObjectProps(_) => {
            if file.object_props.is_empty() {
                return None;
            }
            out.object_props = file.object_props.clone();
        }
        Part::LispFile(path) => {
            let one = file.lisp_files.iter().find(|f| f.is(path))?;
            out.lisp_files.push(one.clone());
        }
        Part::Keys(_) | Part::Partial(_) | Part::Child(..) => return None,
    }
    Some(out)
}

/// Where `part` stands among those of its kind in `file`.
fn place(part: &Part, file: &CuiFile) -> usize {
    fn at<T>(list: &[T], id: &str, of: impl Fn(&T) -> &str) -> Option<usize> {
        list.iter().position(|one| of(one).eq_ignore_ascii_case(id))
    }
    match part {
        Part::Workspace(name) => at(&file.workspaces, name, |w| &w.name),
        Part::Toolbar(alias) => at(&file.toolbars, alias, |t| &t.alias),
        Part::Menu(alias) => at(&file.menus, alias, |m| &m.alias),
        Part::ShortcutMenu(alias) => at(&file.shortcut_menus, alias, |m| &m.alias),
        Part::RibbonTab(alias) => at(&file.ribbon_tabs, alias, |t| &t.alias),
        Part::RibbonPanel(alias) => at(&file.ribbon_panels, alias, |p| &p.alias),
        Part::Command(id) => at(&file.commands, id, |c| &c.id),
        Part::Toolbox(name) => at(&file.toolboxes, name, |t| &t.name),
        Part::LispFile(path) => at(&file.lisp_files, path, |f| &f.path),
        _ => None,
    }
    .unwrap_or(usize::MAX)
}

/// `part` of `file` as it is written, to compare: the IDs of its places,
/// and what they show of their commands, are not in it.
fn text_of(part: &Part, file: &CuiFile) -> Option<String> {
    let mut one = only(part, file)?;
    for workspace in &mut one.workspaces {
        workspace.default = false;
        workspace.known_menus.clear();
        workspace.known_tabs.clear();
        workspace.follows_tabs = false;
    }
    for action in &mut one.double_clicks {
        action.uid.clear();
    }
    for group in &mut one.mouse_buttons {
        group.uid.clear();
        for slot in &mut group.slots {
            slot.uid.clear();
        }
    }
    Some(xml::write(&one))
}

/// How a table of the user's own keys or aliases compares.
fn own_state(theirs: &BTreeMap<String, String>, mine: &BTreeMap<String, String>) -> State {
    all(theirs.iter().map(|(name, command)| match mine.get(name) {
        Some(have) if have.eq_ignore_ascii_case(command) => State::Same,
        Some(_) => State::Differs,
        None => State::New,
    }))
}

/// One state for many: any that differs, else any that is new.
fn all(states: impl Iterator<Item = State>) -> State {
    states.fold(State::Same, |so_far, state| match (so_far, state) {
        (State::Differs, _) | (_, State::Differs) => State::Differs,
        (State::New, _) | (_, State::New) => State::New,
        _ => State::Same,
    })
}

#[cfg(test)]
mod tests {
    use super::super::command::CommandDef;
    use super::super::ribbon::{PanelItem, PanelRow, RibbonPanelDef, RibbonTabDef};
    use super::super::{Accelerator, Flyout, Tool, Toolbar, Workspace, WorkspaceToolbar};
    use super::*;

    fn command(id: &str, macro_: &str) -> CommandDef {
        CommandDef {
            id: id.into(),
            name: id.into(),
            macro_: macro_.into(),
            ..CommandDef::default()
        }
    }

    fn tool(cmd: &str) -> Tool {
        Tool {
            cmd: cmd.into(),
            ..Tool::default()
        }
    }

    fn toolbar(alias: &str, items: Vec<ToolbarItem>) -> Toolbar {
        Toolbar {
            alias: alias.into(),
            title: alias.trim_start_matches("TB_").into(),
            items,
            ..Toolbar::default()
        }
    }

    /// A customization with one of each: a workspace showing a toolbar with
    /// a flyout, a menu and a tab with a panel, all running a command of
    /// its own, which has a key.
    fn sample() -> CuiFile {
        let flyout = Flyout {
            target: "TB_Fly".into(),
            ..Flyout::default()
        };
        let mut workspace = Workspace::named("Mine", "wsMine");
        workspace.menus = Some(vec![WsRef::new("mnMine")]);
        workspace.ribbon_tabs = Some(vec![WsRef::new("rtMine")]);
        workspace.on_switch = vec!["my_line".into()];
        workspace.toolbars = vec![WorkspaceToolbar {
            alias: "TB_Mine".into(),
            ..WorkspaceToolbar::default()
        }];
        let file = CuiFile {
            commands: vec![command("my_line", "^C^C_LINE \\")],
            toolbars: vec![
                toolbar("TB_Mine", vec![ToolbarItem::Flyout(flyout)]),
                toolbar("TB_Fly", vec![ToolbarItem::Tool(tool("my_line"))]),
            ],
            menus: vec![Menu {
                alias: "mnMine".into(),
                title: "&Mine".into(),
                items: vec![super::super::MenuItem::Item(tool("my_line"))],
                ..Menu::default()
            }],
            ribbon_panels: vec![RibbonPanelDef {
                alias: "rpMine".into(),
                title: "Mine".into(),
                rows: vec![PanelRow {
                    items: vec![PanelItem::Button {
                        tool: tool("my_line"),
                        style: Default::default(),
                    }],
                    ..PanelRow::default()
                }],
                ..RibbonPanelDef::default()
            }],
            ribbon_tabs: vec![RibbonTabDef {
                alias: "rtMine".into(),
                title: "Mine".into(),
                panels: vec!["rpMine".into()],
                ..RibbonTabDef::default()
            }],
            workspaces: vec![workspace],
            accelerators: vec![Accelerator {
                key: "Ctrl+Alt+Shift+F11".into(),
                command: "my_line".into(),
            }],
            ..CuiFile::default()
        };
        xml::read(&xml::write(&file)).expect("the sample reads")
    }

    fn with(user: &CuiFile) -> Cui {
        Cui::new(main_cui().clone(), Vec::new(), user.clone())
    }

    fn entries(incoming: &Incoming, cui: &Cui) -> Vec<Entry> {
        incoming.entries(&Mine {
            user: cui.user(),
            resolved: cui.resolved(),
            aliases: &BTreeMap::new(),
            keys: &BTreeMap::new(),
        })
    }

    fn exported(user: &CuiFile) -> Incoming {
        let text = share::pack(user, &Shared::default(), "backup");
        Incoming::new(xml::read(&text).expect("the export reads"))
    }

    fn everything(entries: Vec<Entry>) -> BTreeSet<Item> {
        entries.into_iter().map(|e| e.item).collect()
    }

    /// An exported file brings a fresh OCS back to what it was, a changed
    /// toolbar of OCS and the switch list included; a second time there is
    /// nothing new in it.
    #[test]
    fn an_export_restores_a_fresh_ocs() {
        let mut user = sample();
        let mut draw = main_cui().toolbar("TB_Draw").expect("Draw").clone();
        draw.items.truncate(2);
        user.toolbars.push(draw);
        user.workspace_list = Some(vec![
            WsListEntry::workspace("Mine"),
            WsListEntry::separator(),
            WsListEntry::workspace("Classic"),
        ]);
        user.workspace_known = main_cui()
            .workspaces
            .iter()
            .map(|w| w.uid().to_string())
            .chain(["wsMine".to_string()])
            .collect();
        let before = with(&user);
        let incoming = exported(before.user());

        let fresh = with(&CuiFile::default());
        let rows = entries(&incoming, &fresh);
        assert!(rows.iter().all(|e| e.state == State::New), "{rows:?}");
        let mut restored = CuiFile::default();
        incoming.apply(
            &mut restored,
            fresh.resolved(),
            &everything(rows),
            Clash::Replace,
        );
        let after = with(&restored);
        let (was, now) = (before.resolved(), after.resolved());
        assert_eq!(now.commands, was.commands);
        assert_eq!(now.toolbars, was.toolbars);
        assert_eq!(now.menus, was.menus);
        assert_eq!(now.ribbon_panels, was.ribbon_panels);
        assert_eq!(now.ribbon_tabs, was.ribbon_tabs);
        assert_eq!(now.workspaces, was.workspaces);
        assert_eq!(now.switch_list(), was.switch_list());
        assert_eq!(now.accelerators, was.accelerators);

        let again = entries(&incoming, &after);
        assert!(again.iter().all(|e| e.state == State::Same), "{again:?}");
    }

    /// With Keep both, the user's own stay as they are, and the workspace
    /// that comes in uses the copies of what it came with, all the way down.
    #[test]
    fn a_copy_refers_to_the_copies_that_came_with_it() {
        let mut mine = sample();
        mine.commands[0].macro_ = "^C^C_CIRCLE".into();
        mine.workspaces.clear();
        for title in mine.toolbars.iter_mut().map(|t| &mut t.title) {
            title.push_str(" of mine");
        }
        let here = with(&mine);
        let mut user = here.user().clone();
        let ticked = [Item::Part(Part::Workspace("Mine".into()))].into();
        let done =
            Incoming::new(sample()).apply(&mut user, here.resolved(), &ticked, Clash::KeepBoth);
        assert_eq!(done.workspaces, ["Mine"]);

        let after = with(&user);
        let now = after.resolved();
        for toolbar in &here.user().toolbars {
            assert_eq!(after.user().toolbar(&toolbar.alias), Some(toolbar));
        }
        assert_eq!(now.command("my_line").unwrap().macro_, "^C^C_CIRCLE");

        let workspace = now.workspace("Mine").expect("it came");
        let copy = now.command(&workspace.on_switch[0]).expect("its command");
        assert_ne!(copy.id, "my_line");
        assert_eq!(copy.macro_, "^C^C_LINE \\");
        let shown = &workspace.toolbars[0].alias;
        assert_ne!(shown, "TB_Mine");
        let ToolbarItem::Flyout(flyout) = &now.toolbar(shown).unwrap().items[0] else {
            panic!("the flyout");
        };
        assert_ne!(flyout.target, "TB_Fly");
        let ToolbarItem::Tool(button) = &now.toolbar(&flyout.target).unwrap().items[0] else {
            panic!("the button");
        };
        assert_eq!(button.cmd, copy.id);
        // The menu is written the same here, but it runs the other command.
        let menu = &workspace.menus.as_ref().expect("its menus")[0];
        let super::super::MenuItem::Item(entry) = &now.menu(&menu.id).unwrap().items[0] else {
            panic!("the item");
        };
        assert_eq!(entry.cmd, copy.id);
    }
}
