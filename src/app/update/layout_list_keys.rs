//! Up and Down in the lists of the Layer States Manager, the Layout Manager
//! and the Rename dialog after a click in them. Each step sends the message of
//! a click on the row it reaches.

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::ui::list_keys::step;
use crate::ui::messages::ArrowKey;
use crate::ui::window::layer_state_manager::{self, LayerStateMsg};
use crate::ui::window::layout_manager::{self, LayoutManagerMsg};
use crate::ui::window::rename::{self, RenameMsg};

impl OpenCADStudio {
    /// The names the Layer States Manager lists, in its order.
    pub(super) fn layer_state_rows(&self) -> Vec<String> {
        let states = self.tabs[self.active_tab]
            .scene
            .session
            .document
            .layer_states();
        layer_state_manager::shown_states(&states, &self.layer_manager.layer_state.filter)
            .into_iter()
            .map(|state| state.name.clone())
            .collect()
    }

    pub(super) fn layer_state_list_step(&mut self, direction: ArrowKey) -> Task<Message> {
        let manager = &self.layer_manager.layer_state;
        if !manager.list_keys.active {
            return Task::none();
        }
        let rows = self.layer_state_rows();
        let at = manager
            .selected
            .as_deref()
            .and_then(|name| rows.iter().position(|row| row.eq_ignore_ascii_case(name)));
        let Some(to) = step(at, rows.len(), 1, direction) else {
            return Task::none();
        };
        let select = LayerStateMsg::ManagerSelect(rows[to].clone());
        let selected = self.update(Message::LayerState(select));
        let manager = &mut self.layer_manager.layer_state;
        if manager.list_view_rows != rows.len() {
            return selected;
        }
        let shown = manager
            .list_keys
            .show_row(layer_state_manager::list_id(), to, rows.len());
        Task::batch([selected, shown])
    }

    pub(super) fn layout_manager_list_step(&mut self, direction: ArrowKey) -> Task<Message> {
        if !self.layout_ui.layout_manager_keys.active {
            return Task::none();
        }
        let rows = self.tabs[self.active_tab].scene.layout_names();
        let at = rows
            .iter()
            .position(|row| *row == self.layout_ui.layout_manager_selected);
        let Some(to) = step(at, rows.len(), 1, direction) else {
            return Task::none();
        };
        let select = LayoutManagerMsg::Select(rows[to].clone());
        let selected = self.update(Message::LayoutManager(select));
        let shown =
            self.layout_ui
                .layout_manager_keys
                .show_row(layout_manager::list_id(), to, rows.len());
        Task::batch([selected, shown])
    }

    /// Up or Down in the list clicked last: the kinds or the items.
    pub(super) fn rename_list_step(&mut self, direction: ArrowKey) -> Task<Message> {
        let Some(state) = self.dialogs.rename_dialog.as_ref() else {
            return Task::none();
        };
        if state.kind_keys.active {
            let count = rename::KINDS.len();
            let Some(to) = step(Some(state.kind), count, 1, direction) else {
                return Task::none();
            };
            let selected = self.update(Message::Rename(RenameMsg::Kind(to)));
            let shown = self
                .dialogs
                .rename_dialog
                .as_mut()
                .map_or_else(Task::none, |state| {
                    state.kind_keys.show_row(rename::kind_list_id(), to, count)
                });
            return Task::batch([selected, shown]);
        }
        if !state.item_keys.active {
            return Task::none();
        }
        let at = state
            .item
            .as_ref()
            .and_then(|item| state.items.iter().position(|row| row == item));
        let count = state.items.len();
        let Some(to) = step(at, count, 1, direction) else {
            return Task::none();
        };
        let name = state.items[to].clone();
        let selected = self.update(Message::Rename(RenameMsg::Item(name)));
        let shown = self
            .dialogs
            .rename_dialog
            .as_mut()
            .filter(|state| state.item_view_rows == count)
            .map_or_else(Task::none, |state| {
                state.item_keys.show_row(rename::item_list_id(), to, count)
            });
        Task::batch([selected, shown])
    }
}
