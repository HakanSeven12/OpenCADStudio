//! The Selection Sets palette (NAMEDSELOPEN): its rows and their cache.

use super::*;
use crate::ui::window::named_selections::{RowsKey, SetRow};

#[cfg(test)]
thread_local! {
    /// How many times the rows were built, for the tests.
    pub(super) static ROW_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl OpenCADStudio {
    /// Open or close the Selection Sets palette.
    pub(in crate::app) fn set_named_selections_palette(&mut self, open: bool) {
        let id = crate::ui::dock::PanelId::NamedSelections;
        if open != self.palettes.named_selections.show {
            // Off each time the palette opens; a second NAMEDSELOPEN keeps it.
            self.palettes.named_selections.show_hidden = false;
        }
        self.palettes.named_selections.show = open;
        if open {
            self.dock_open_at_default(id);
            self.refresh_named_selections_palette();
        } else {
            self.palettes.named_selections.close_boxes();
            self.apply_named_selection_reveal();
            self.dock_unpeek(id);
        }
    }

    /// Whether the picked set of the active tab is hidden or isolated now.
    fn update_picked_visibility(&mut self) {
        let i = self.active_tab;
        self.palettes.named_selections.picked_visibility = self
            .palettes.named_selections
            .picked
            .as_ref()
            .map(|name| self.tabs[i].scene.named_selection_visibility(name))
            .unwrap_or_default();
    }

    /// Reveal the picked set's members in the current space of the active
    /// tab while "Show hidden and locked" is on, and nothing anywhere else.
    /// Each scene redraws only the handles that change.
    pub(in crate::app) fn apply_named_selection_reveal(&mut self) {
        let i = self.active_tab;
        let palette = &self.palettes.named_selections;
        // After a tab switch the pick is for the last tab until the rows are
        // built again.
        let same_tab = palette.key().is_none_or(|key| key.tab == self.tabs[i].id);
        let mut desired = match &palette.picked {
            Some(name) if palette.show && palette.show_hidden && same_tab => {
                self.tabs[i].scene.named_selection_members_here(name)
            }
            _ => Vec::new(),
        };
        desired.extend(self.faded_visibility_members());
        for (j, tab) in self.tabs.iter_mut().enumerate() {
            if j == i {
                tab.scene.set_revealed(&desired);
            } else if !tab.scene.session.visibility.revealed.is_empty() {
                tab.scene.set_revealed(&[]);
            }
        }
    }

    /// What the rows of tab `i` depend on.
    fn named_selections_key(&self, i: usize) -> RowsKey {
        let scene = &self.tabs[i].scene;
        // Wrapping-mul fold over (handle, flags) instead of a SipHash tuple
        // hash per layer, per message while the palette is open. Each
        // layer's term binds its flags to its own handle (handle term plus
        // flags term, added before the XOR), so moving a flag from one
        // layer to another changes the signature. The key is only
        // equality-compared in-session; count is seeded.
        let mut sig = scene.session.document.layers.len() as u64;
        let layers_iter = scene.session.document.layers.iter();
        for layer in layers_iter {
            let flags = (layer.flags.off as u64)
                | ((layer.flags.frozen as u64) << 1)
                | ((layer.flags.locked as u64) << 2);
            sig ^= layer
                .handle
                .value()
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(flags.wrapping_mul(0xC2B2_AE3D_27D4_EB4F).wrapping_add(1));
        }
        let layers_sig = sig;
        RowsKey {
            tab: self.tabs[i].id,
            sets_epoch: scene.epochs.named_selections_epoch,
            geometry_epoch: scene.epochs.geometry_epoch,
            layers: layers_sig,
            space: scene.interaction_block_handle(),
            pick_locked: self.prefs.pick_locked,
        }
    }

    /// Build the rows of the open palette again when what they depend on
    /// changed. One pass over the members of each set.
    pub(in crate::app) fn refresh_named_selections_palette(&mut self) {
        if !self.palettes.named_selections.show {
            return;
        }
        let i = self.active_tab;
        if self.palettes.named_selections.key() == Some(self.named_selections_key(i)) {
            return;
        }
        // The reveal first: it moves the geometry epoch, and the counts
        // count a revealed member as one a pick can reach.
        self.apply_named_selection_reveal();
        let key = self.named_selections_key(i);
        #[cfg(test)]
        ROW_BUILDS.with(|count| count.set(count.get() + 1));
        let rows = self.tabs[i]
            .scene
            .named_selection_counts()
            .into_iter()
            .map(|(name, members, out_of_reach)| SetRow {
                name,
                members,
                out_of_reach,
            })
            .collect();
        self.palettes.named_selections.set_rows(key, rows);
        self.update_picked_visibility();
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn on_named_selections(
        &mut self,
        message: crate::ui::window::named_selections::NamedSelectionsMsg,
    ) -> Task<Message> {
        use crate::modules::draw::groups::namedsel::Gather;
        use crate::ui::window::named_selections::NamedSelectionsMsg as Msg;
        let i = self.active_tab;
        match message {
            Msg::Pick { name, add } => {
                let same = self
                    .palettes.named_selections
                    .picked
                    .as_ref()
                    .is_some_and(|picked| picked.eq_ignore_ascii_case(&name));
                if !same {
                    // The Rename box is for the picked set only.
                    self.palettes.named_selections.rename = None;
                }
                if !(add || self.keys.shift_down) {
                    self.tabs[i].scene.session.deselect_all();
                }
                if self.palettes.named_selections.show_hidden
                    && self.tabs[i].scene.named_selection(&name).is_some()
                {
                    // Reveal the new set before its members are selected.
                    self.palettes.named_selections.picked = Some(name.clone());
                    self.apply_named_selection_reveal();
                }
                if let Some(saved) = self.select_named_selection_members(i, &name) {
                    self.palettes.named_selections.picked = Some(saved);
                }
                self.update_picked_visibility();
                Task::none()
            }
            Msg::ShowHidden(on) => {
                self.palettes.named_selections.show_hidden = on;
                self.apply_named_selection_reveal();
                Task::none()
            }
            Msg::SaveStart => {
                self.palettes.named_selections.save_name = Some(String::new());
                Task::none()
            }
            Msg::SaveName(text) => {
                self.palettes.named_selections.save_name = Some(text);
                Task::none()
            }
            Msg::SaveCancel => {
                self.palettes.named_selections.save_name = None;
                Task::none()
            }
            Msg::SaveSubmit => {
                let Some(name) = self.palettes.named_selections.save_name.clone() else {
                    return Task::none();
                };
                let name = name.trim().to_string();
                if !self.named_selection_name_is_valid(&name) {
                    return Task::none();
                }
                self.palettes.named_selections.save_name = None;
                let task = self.named_selection_change(i, Gather::Save, &name);
                if self.tabs[i].scene.named_selection(&name).is_some() {
                    self.palettes.named_selections.picked = Some(name);
                    self.update_picked_visibility();
                }
                task
            }
            Msg::Add | Msg::Remove => {
                let Some(name) = self.palettes.named_selections.picked.clone() else {
                    return Task::none();
                };
                let gather = if matches!(message, Msg::Add) {
                    Gather::Add
                } else {
                    Gather::Remove
                };
                self.named_selection_change(i, gather, &name)
            }
            Msg::RenameStart => {
                self.palettes.named_selections.rename = self.palettes.named_selections.picked.clone();
                Task::none()
            }
            Msg::RenameName(text) => {
                if self.palettes.named_selections.rename.is_some() {
                    self.palettes.named_selections.rename = Some(text);
                }
                Task::none()
            }
            Msg::RenameCancel => {
                self.palettes.named_selections.rename = None;
                Task::none()
            }
            Msg::RenameSubmit => self.rename_picked_selection(),
            Msg::Delete => {
                let Some(name) = self.palettes.named_selections.picked.take() else {
                    return Task::none();
                };
                self.palettes.named_selections.rename = None;
                // Not in Repeat or the recall: the user clicked a button.
                self.dispatch_unrecorded(&format!("NAMEDSEL DELETE {name}"))
            }
            Msg::Scrolled { offset, height } => {
                self.palettes.named_selections.scroll = (offset, height);
                Task::none()
            }
            Msg::Unhide => self.unhide_picked_selection(),
            // A command the user could type, so Repeat keeps it, as typed.
            Msg::Unisolate => self.dispatch_command("UNISOLATEOBJECTS"),
            Msg::Hide | Msg::Isolate => self.hide_picked_selection(if matches!(message, Msg::Hide) {
                "HIDEOBJECTS"
            } else {
                "ISOLATEOBJECTS"
            }),
        }
    }

    /// Selects the picked set and hides or isolates it with `command`.
    fn hide_picked_selection(&mut self, command: &str) -> Task<Message> {
        let i = self.active_tab;
        let Some(name) = self.palettes.named_selections.picked.clone() else {
            return Task::none();
        };
        self.tabs[i].scene.session.deselect_all();
        if self.select_named_selection_members(i, &name).is_none() {
            return Task::none();
        }
        // A command the user could type, so Repeat keeps it, as typed.
        self.dispatch_command(command)
    }

    fn unhide_picked_selection(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(name) = self.palettes.named_selections.picked.clone() else {
            return Task::none();
        };
        let members = self.tabs[i].scene.named_selection_members_here(&name);
        // One undo step, as HIDEOBJECTS takes one.
        let scene = &self.tabs[i].scene;
        let before = scene.session.visibility.object_isolation.clone();
        let selected_before = scene
            .session
            .selection_set
            .selected
            .iter()
            .copied()
            .collect();
        let shown = self.tabs[i].scene.unhide_objects(&members);
        self.push_object_visibility_history(
            i,
            crate::app::tab_document::HistoryLabel::Message("Unhide"),
            before,
            selected_before,
        );
        self.command_line
            .push_info(crate::tf!("{shown} objects shown.").as_ref());
        self.update_picked_visibility();
        Task::none()
    }

    /// Renames the picked set to the name typed in the Rename box.
    fn rename_picked_selection(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let (Some(old), Some(new)) = (
            self.palettes.named_selections.picked.clone(),
            self.palettes.named_selections.rename.clone(),
        ) else {
            return Task::none();
        };
        let new = new.trim().to_string();
        if !self.named_selection_name_is_valid(&new) {
            return Task::none();
        }
        // Not in Repeat or the recall: the user clicked a button.
        let task = self.dispatch_unrecorded(&format!("NAMEDSEL RENAME {old} {new}"));
        // Renamed when the new name is a set and the old one is not
        // (or only the case changed).
        let scene = &self.tabs[i].scene;
        let renamed = scene.named_selection(&new).is_some()
            && (scene.named_selection(&old).is_none() || old.eq_ignore_ascii_case(&new));
        if renamed {
            self.palettes.named_selections.picked = Some(new);
            self.update_picked_visibility();
            self.palettes.named_selections.rename = None;
        }
        task
    }

    /// Select, with grips, the members of a set that a pick can reach, and
    /// say how many were left out and why. Returns the saved name, or `None`
    /// (with a message) when no set has that name.
    fn select_named_selection_members(&mut self, i: usize, name: &str) -> Option<String> {
        let Some(recall) = self.tabs[i].scene.named_selection_recall(name) else {
            self.command_line
                .push_error(crate::tf!("NAMEDSEL: no selection set named '{name}'.").as_ref());
            return None;
        };
        for &handle in &recall.selectable {
            self.tabs[i].scene.select_entity(handle, false);
        }
        self.refresh_properties();
        self.refresh_selected_grips();
        self.report_named_selection_left_out(&recall);
        Some(recall.name)
    }

    /// Whether a name typed in the palette may name a set; if not, say why.
    fn named_selection_name_is_valid(&mut self, name: &str) -> bool {
        if name.contains(char::is_whitespace) {
            self.command_line
                .push_error(crate::t!("NAMEDSEL: a selection set name has no spaces.").as_ref());
            return false;
        }
        if !super::named_selections::valid_named_selection_name(name) {
            self.command_line
                .push_error(crate::tf!("NAMEDSEL: '{name}' is not a valid name.").as_ref());
            return false;
        }
        true
    }

    /// Save, add or remove the objects selected now under `name`; with
    /// nothing selected, start NAMEDSEL at "Select objects:" for that name.
    fn named_selection_change(
        &mut self,
        i: usize,
        gather: crate::modules::draw::groups::namedsel::Gather,
        name: &str,
    ) -> Task<Message> {
        use crate::modules::draw::groups::namedsel::Gather;
        let sub = match gather {
            Gather::Save => "SAVE",
            Gather::Add => "ADD",
            Gather::Remove => "REMOVE",
        };
        let selection = self.tabs[i].scene.selected_handles_in_order();
        if selection.is_empty() {
            // Through the dispatcher, so that the command that runs ends
            // first, as for a command typed at the command line; not in
            // Repeat or the recall, as the user clicked a button.
            return self.dispatch_unrecorded(&format!("NAMEDSEL _GATHER {sub} {name}"));
        }
        let mut text = format!("NAMEDSEL {sub} {name}");
        for handle in &selection {
            use std::fmt::Write;
            let _ = write!(text, " {:X}", handle.value());
        }
        // Not in Repeat or the recall: the user clicked a button, and a line
        // with every handle is not a command to run again.
        self.dispatch_unrecorded(&text)
    }
}

fn start_named_selections_open(app: &mut OpenCADStudio, _: &str, _: usize) -> Option<Task<Message>> {
    app.set_named_selections_palette(true);
    Some(Task::none())
}

fn start_named_selections_close(app: &mut OpenCADStudio, _: &str, _: usize) -> Option<Task<Message>> {
    app.set_named_selections_palette(false);
    Some(Task::none())
}

inventory::submit!(AppCommandStart::new(&["NAMEDSELOPEN"], start_named_selections_open));
inventory::submit!(AppCommandPrefix { prefix: "NAMEDSELOPEN ", start: start_named_selections_open });
inventory::submit!(AppCommandStart::new(&["NAMEDSELCLOSE"], start_named_selections_close));
inventory::submit!(AppCommandPrefix { prefix: "NAMEDSELCLOSE ", start: start_named_selections_close });
