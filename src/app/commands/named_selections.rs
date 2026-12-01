//! NAMEDSEL: selection sets saved by name in the drawing. The typed form
//! `NAMEDSEL <SAVE|RECALL|ADD|REMOVE|RENAME|DELETE|?> ...` makes each change; the
//! interactive command collects its input and dispatches that form.

use super::*;
use crate::scene::{NamedSelectionRecall, Scene};
use document::Handle;

/// Why a set was not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum NamedSelectionSaveError {
    InvalidName,
    NothingToSave,
}

/// A change of the members of a set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum NamedSelectionChange {
    Add,
    Remove,
}

/// A name a set may take: a symbol name (as a block name) of at most 255
/// characters, with no spaces, because the typed form splits on them.
pub(in crate::app) fn valid_named_selection_name(name: &str) -> bool {
    name.chars().count() <= 255
        && !name.contains(char::is_whitespace)
        && crate::scene::valid_block_name(name)
}

/// What the Target row of Quick Select and FILTER shows besides their own
/// state: the saved names that start with the typed name, and what stops the
/// matches from going to the set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::app) struct SetTargetRow {
    pub suggestions: Vec<String>,
    pub problem: Option<String>,
}

/// The saved names that a Target row suggests at most.
const SET_SUGGESTIONS: usize = 6;

/// The Select button's text for the Set target.
pub(in crate::app) fn set_target_caption(
    result: crate::app::QSelectResult,
    count: usize,
    name: &str,
) -> String {
    match result {
        crate::app::QSelectResult::New => crate::tf!("Save {} as {}", count, name).into_owned(),
        crate::app::QSelectResult::Add => crate::tf!("Add {} to {}", count, name).into_owned(),
        crate::app::QSelectResult::Remove => {
            crate::tf!("Remove {} from {}", count, name).into_owned()
        }
    }
}

impl OpenCADStudio {
    /// The Target row of the active tab's Quick Select or FILTER; `None`
    /// when the dialog works for another command or a block dialog, which
    /// take the matches as the selection.
    pub(in crate::app) fn set_target_row(
        &self,
        target: crate::app::QSelectTarget,
        result: crate::app::QSelectResult,
        name: &str,
    ) -> Option<SetTargetRow> {
        if self.selection_ui.transparent_select.is_some() || self.block_dialog_waits() {
            return None;
        }
        if target == crate::app::QSelectTarget::Selection {
            return Some(SetTargetRow::default());
        }
        let i = self.active_tab;
        let typed = name.to_lowercase();
        let suggestions = self.tabs[i]
            .scene
            .named_selection_names()
            .into_iter()
            .filter(|saved| {
                let saved = saved.to_lowercase();
                saved.starts_with(&typed) && saved != typed
            })
            .take(SET_SUGGESTIONS)
            .collect();
        let problem = self
            .set_target_problem_in(i, target, result, name)
            .map(|problem| Self::set_target_problem_text(problem, name));
        Some(SetTargetRow {
            suggestions,
            problem,
        })
    }

    /// What stops Quick Select or FILTER from sending its matches to the
    /// target in tab `i`.
    pub(in crate::app) fn set_target_problem_in(
        &self,
        i: usize,
        target: crate::app::QSelectTarget,
        result: crate::app::QSelectResult,
        name: &str,
    ) -> Option<crate::app::SetTargetProblem> {
        crate::app::set_target_problem(
            target,
            result,
            name,
            valid_named_selection_name(name),
            self.tabs[i].scene.has_named_selection(name),
        )
    }

    /// What the dialogs say for `problem` with the set `name`.
    pub(in crate::app) fn set_target_problem_text(
        problem: crate::app::SetTargetProblem,
        name: &str,
    ) -> String {
        use crate::app::SetTargetProblem as P;
        match problem {
            P::NoName => crate::t!("Name the set first").into_owned(),
            P::HasSpace => crate::t!("NAMEDSEL: a selection set name has no spaces.").into_owned(),
            P::InvalidName => crate::tf!("NAMEDSEL: '{name}' is not a valid name.").into_owned(),
            P::NoSuchSet => crate::tf!("NAMEDSEL: no selection set named '{name}'.").into_owned(),
        }
    }

    /// Send Quick Select's or FILTER's matches to the set `name`: New saves
    /// them as the set, Add and Remove change it. The typed form of NAMEDSEL,
    /// as at the command line, so each is one undo step.
    pub(in crate::app) fn send_matches_to_set(
        &mut self,
        result: crate::app::QSelectResult,
        name: &str,
        matches: &[Handle],
    ) -> Task<Message> {
        use std::fmt::Write;
        let sub = match result {
            crate::app::QSelectResult::New => "SAVE",
            crate::app::QSelectResult::Add => "ADD",
            crate::app::QSelectResult::Remove => "REMOVE",
        };
        let mut text = format!("NAMEDSEL {sub} {name}");
        for handle in matches {
            let _ = write!(text, " {:X}", handle.value());
        }
        // Not in Repeat or the recall: the user ran Quick Select or FILTER,
        // not this line with every handle.
        self.dispatch_unrecorded(&text)
    }

    /// Save a set in one undo step. Returns whether a set was replaced and
    /// how many members the set holds.
    pub(in crate::app) fn save_named_selection_step(
        &mut self,
        i: usize,
        name: &str,
        handles: &[Handle],
    ) -> Result<(bool, usize), NamedSelectionSaveError> {
        if !valid_named_selection_name(name) {
            return Err(NamedSelectionSaveError::InvalidName);
        }
        let scene = &self.tabs[i].scene;
        if !handles
            .iter()
            .any(|handle| scene.session.document.get_entity(*handle).is_some())
        {
            return Err(NamedSelectionSaveError::NothingToSave);
        }
        let pending = self.begin_undo(i, "NAMEDSEL", 0, true);
        let replaced = self.tabs[i].scene.save_named_selection(name, handles);
        self.tabs[i].dirty = true;
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        let count = self.tabs[i]
            .scene
            .named_selection(name)
            .map_or(0, |(_, members)| members.len());
        Ok((replaced, count))
    }

    /// Add objects to a set or remove them, in one undo step. Returns `None`
    /// when no set has that name, else how many members changed; nothing
    /// changed takes no undo step and leaves the drawing unmodified.
    pub(in crate::app) fn change_named_selection_step(
        &mut self,
        i: usize,
        name: &str,
        handles: &[Handle],
        change: NamedSelectionChange,
    ) -> Option<usize> {
        self.tabs[i].scene.named_selection(name)?;
        let pending = self.begin_undo(i, "NAMEDSEL", 0, true);
        let scene = &mut self.tabs[i].scene;
        let count = match change {
            NamedSelectionChange::Add => scene.add_to_named_selection(name, handles),
            NamedSelectionChange::Remove => scene.remove_from_named_selection(name, handles),
        };
        if count.is_some_and(|count| count > 0) {
            self.tabs[i].dirty = true;
            if let Some(pending) = pending {
                self.commit_undo_delta(i, pending);
            }
        } else if pending.is_some() {
            // Nothing changed: end the recording with no undo step. The
            // block editor's delta keeps a structure image, so a commit of
            // an empty recording would still push a step there.
            let _ = self.tabs[i].scene.session.take_undo_recording();
        }
        count
    }

    /// Run a rename or delete of a set in one undo step.
    fn named_selection_edit_step(&mut self, i: usize, edit: impl FnOnce(&mut Scene) -> bool) {
        let pending = self.begin_undo(i, "NAMEDSEL", 0, true);
        if edit(&mut self.tabs[i].scene) {
            self.tabs[i].dirty = true;
        }
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
    }

    /// Say how many members a recall found, and how many it left out.
    fn report_named_selection_recall(&mut self, recall: &NamedSelectionRecall) {
        let found = recall.selectable.len();
        self.command_line
            .push_info(crate::tf!("{found} found").as_ref());
        self.report_named_selection_left_out(recall);
    }

    /// Say how many members a recall left out, and why.
    pub(in crate::app) fn report_named_selection_left_out(
        &mut self,
        recall: &NamedSelectionRecall,
    ) {
        if recall.erased > 0 {
            let count = recall.erased;
            self.command_line
                .push_info(crate::tf!("{count} erased objects not selected.").as_ref());
        }
        if recall.other_space > 0 {
            let count = recall.other_space;
            self.command_line
                .push_info(crate::tf!("{count} objects in other spaces not selected.").as_ref());
        }
        if recall.unpickable > 0 {
            let count = recall.unpickable;
            self.command_line
                .push_info(crate::tf!("{count} hidden or locked objects not selected.").as_ref());
        }
    }

    pub(super) fn dispatch_named_selections(
        &mut self,
        cmd: &str,
        i: usize,
    ) -> Option<Task<Message>> {
        let mut words = cmd.split_whitespace();
        if !words.next()?.eq_ignore_ascii_case("NAMEDSEL") {
            return None;
        }
        let words: Vec<&str> = words.collect();
        let Some(sub) = words.first().map(|word| word.to_ascii_uppercase()) else {
            // NAMEDSEL on its own: Save takes the objects selected now.
            use crate::modules::draw::groups::namedsel::NamedSelCommand;
            let scene = &self.tabs[i].scene;
            let names = scene
                .named_selections()
                .into_iter()
                .map(|(name, _)| name)
                .collect();
            let command = NamedSelCommand::new(scene.selected_handles_in_order(), names);
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return Some(Task::none());
        };
        let arg = |index: usize| words.get(index).copied().unwrap_or("");
        match sub.as_str() {
            "SAVE" => {
                let name = arg(1);
                let handles: Vec<Handle> = words
                    .iter()
                    .skip(2)
                    .filter_map(|word| u64::from_str_radix(word, 16).ok())
                    .map(Handle::new)
                    .collect();
                match self.save_named_selection_step(i, name, &handles) {
                    Ok((replaced, count)) => {
                        let text = if replaced {
                            crate::tf!("Selection set \"{name}\" replaced ({count} objects).")
                        } else {
                            crate::tf!("Selection set \"{name}\" saved ({count} objects).")
                        };
                        self.command_line.push_output(text.as_ref());
                    }
                    Err(NamedSelectionSaveError::InvalidName) => self
                        .command_line
                        .push_error(crate::tf!("NAMEDSEL: '{name}' is not a valid name.").as_ref()),
                    Err(NamedSelectionSaveError::NothingToSave) => self
                        .command_line
                        .push_error(crate::t!("NAMEDSEL: nothing to save.").as_ref()),
                }
            }
            "RECALL" => {
                let name = arg(1);
                let Some(recall) = self.tabs[i].scene.named_selection_recall(name) else {
                    self.command_line.push_error(
                        crate::tf!("NAMEDSEL: no selection set named '{name}'.").as_ref(),
                    );
                    return Some(Task::none());
                };
                for &handle in &recall.selectable {
                    self.tabs[i].scene.select_entity(handle, false);
                }
                self.refresh_properties();
                self.refresh_selected_grips();
                self.report_named_selection_recall(&recall);
            }
            sub @ ("ADD" | "REMOVE") => {
                let change = if sub == "ADD" {
                    NamedSelectionChange::Add
                } else {
                    NamedSelectionChange::Remove
                };
                let Some((name, _)) = self.tabs[i].scene.named_selection(arg(1)) else {
                    let name = arg(1);
                    self.command_line.push_error(
                        crate::tf!("NAMEDSEL: no selection set named '{name}'.").as_ref(),
                    );
                    return Some(Task::none());
                };
                let handles: Vec<Handle> = words
                    .iter()
                    .skip(2)
                    .filter_map(|word| u64::from_str_radix(word, 16).ok())
                    .map(Handle::new)
                    .collect();
                let count = self
                    .change_named_selection_step(i, &name, &handles, change)
                    .unwrap_or(0);
                let text = match (change, count) {
                    (NamedSelectionChange::Add, 0) => {
                        crate::tf!("NAMEDSEL: no objects added to '{name}'.")
                    }
                    (NamedSelectionChange::Remove, 0) => {
                        crate::tf!("NAMEDSEL: no objects removed from '{name}'.")
                    }
                    (NamedSelectionChange::Add, _) => {
                        crate::tf!("{count} objects added to selection set \"{name}\".")
                    }
                    (NamedSelectionChange::Remove, _) => {
                        crate::tf!("{count} objects removed from selection set \"{name}\".")
                    }
                };
                if count == 0 {
                    self.command_line.push_info(text.as_ref());
                } else {
                    self.command_line.push_output(text.as_ref());
                }
            }
            "_GATHER" => {
                // The Selection Sets palette: NAMEDSEL at "Select objects:"
                // for a Save, Add or Remove under a name given in advance.
                use crate::modules::draw::groups::namedsel::{Gather, NamedSelCommand};
                let gather = match arg(1).to_ascii_uppercase().as_str() {
                    "SAVE" => Gather::Save,
                    "ADD" => Gather::Add,
                    "REMOVE" => Gather::Remove,
                    _ => return Some(Task::none()),
                };
                let names = self.tabs[i]
                    .scene
                    .named_selections()
                    .into_iter()
                    .map(|(name, _)| name)
                    .collect();
                let command = NamedSelCommand::gather_for(gather, arg(2).to_string(), names);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            "RENAME" => {
                let (old, new) = (arg(1), arg(2));
                let scene = &self.tabs[i].scene;
                if scene.named_selection(old).is_none() {
                    let name = old;
                    self.command_line.push_error(
                        crate::tf!("NAMEDSEL: no selection set named '{name}'.").as_ref(),
                    );
                } else if !valid_named_selection_name(new) {
                    let name = new;
                    self.command_line
                        .push_error(crate::tf!("NAMEDSEL: '{name}' is not a valid name.").as_ref());
                } else if scene
                    .named_selection(new)
                    .is_some_and(|(found, _)| !found.eq_ignore_ascii_case(old))
                {
                    let name = new;
                    self.command_line.push_error(
                        crate::tf!("NAMEDSEL: a selection set named '{name}' already exists.")
                            .as_ref(),
                    );
                } else {
                    self.named_selection_edit_step(i, |scene| {
                        scene.rename_named_selection(old, new)
                    });
                    self.command_line.push_output(
                        crate::tf!("NAMEDSEL: renamed '{old}' to '{new}'.").as_ref(),
                    );
                }
            }
            "DELETE" => {
                let name = arg(1);
                if self.tabs[i].scene.named_selection(name).is_none() {
                    self.command_line.push_error(
                        crate::tf!("NAMEDSEL: no selection set named '{name}'.").as_ref(),
                    );
                } else {
                    self.named_selection_edit_step(i, |scene| {
                        scene.delete_named_selection(name)
                    });
                    self.command_line
                        .push_output(crate::tf!("NAMEDSEL: deleted '{name}'.").as_ref());
                }
            }
            "?" | "LIST" => {
                let sets = self.tabs[i].scene.named_selections();
                if sets.is_empty() {
                    self.command_line.push_info(
                        crate::t!("NAMEDSEL: no selection sets in this drawing.").as_ref(),
                    );
                } else {
                    self.command_line
                        .push_output(crate::t!("Selection sets:").as_ref());
                    for (name, members) in sets {
                        let count = members.len();
                        self.command_line
                            .push_output(crate::tf!("{name} ({count} objects)").as_ref());
                    }
                }
            }
            _ => self.command_line.push_error(
                crate::t!(
                    "Usage: NAMEDSEL [SAVE <name> <handle>... | RECALL <name> | ADD <name> <handle>... | REMOVE <name> <handle>... | RENAME <old> <new> | DELETE <name> | ?]"
                )
                .as_ref(),
            ),
        }
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 130,
    dispatch: |app, cmd, i| app.dispatch_named_selections(cmd, i),
});
