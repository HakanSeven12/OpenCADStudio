//! The Purge dialog: lists what PURGE can remove and runs the command on the
//! ticked items.

use super::{Message, ModalKind, OpenCADStudio};
use crate::ui::window::purge::{PurgeMsg, State, KINDS};
use iced::Task;
use rustc_hash::FxHashMap;

#[cfg(test)]
mod tests;

/// Restricts the next PURGE to the dialog's choice.
pub(crate) struct PurgeOnly {
    /// Names initially listed and whether any row with that name was chosen.
    listed: [FxHashMap<String, bool>; KINDS],
    /// Also what removing them frees (it was not listed).
    nested: bool,
}

impl PurgeOnly {
    pub(crate) fn allows(&self, kind: usize, name: &str) -> bool {
        self.listed[kind].get(name).copied().unwrap_or(self.nested)
    }
}

impl OpenCADStudio {
    fn purge_lists(&self) -> [Vec<String>; KINDS] {
        let i = self.active_tab;
        let open_edits: Vec<document::Handle> = self.tabs[i]
            .block_edits
            .iter()
            .map(|session| session.br_handle)
            .collect();
        let mut lists = super::commands::purge_pass(
            &self.tabs[i].scene.session.document,
            &open_edits,
            [true; KINDS],
            &self.tabs[i].active_mleader_style,
        );
        for list in &mut lists {
            list.sort_by_cached_key(|name| name.to_lowercase());
        }
        lists
    }

    pub(in crate::app) fn open_purge_dialog(&mut self) {
        let (nested, offset) = self
            .dialogs
            .purge_dialog
            .as_ref()
            .map_or((true, 0.0), |state| (state.nested, state.offset));
        self.dialogs.purge_dialog = Some(State::new(self.purge_lists(), nested, offset));
        self.active_modal = Some(ModalKind::Purge);
        self.reset_modal_geometry();
    }

    pub(in crate::app) fn on_purge_dialog(&mut self, msg: PurgeMsg) -> Task<Message> {
        let Some(state) = self.dialogs.purge_dialog.as_mut() else {
            return Task::none();
        };
        let everything = match msg {
            PurgeMsg::Item(kind, index) => {
                state.toggle_item(kind, index);
                return Task::none();
            }
            PurgeMsg::Kind(kind) => {
                state.toggle_kind(kind);
                return Task::none();
            }
            PurgeMsg::Scrolled(offset) => {
                state.offset = offset;
                return Task::none();
            }
            PurgeMsg::Nested(nested) => {
                state.nested = nested;
                return Task::none();
            }
            PurgeMsg::PurgeChecked => false,
            PurgeMsg::PurgeAll => true,
        };
        // Purge All with nesting enabled has no restriction. Otherwise move
        // the names into one lookup before rebuilding the remaining list.
        self.dialogs.purge_only = (!everything || !state.nested).then(|| PurgeOnly {
            listed: std::mem::take(&mut state.items).map(|items| {
                let mut listed = FxHashMap::default();
                for (name, ticked) in items {
                    *listed.entry(name).or_default() |= everything || ticked;
                }
                listed
            }),
            nested: state.nested,
        });
        // The dialog's own pass also takes the geometry it lists.
        let task = self.dispatch_command("PURGE DIALOG");
        self.dialogs.purge_only = None;
        // What is left, as the dialog stays open.
        self.open_purge_dialog();
        task
    }
}
