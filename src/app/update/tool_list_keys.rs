//! Up and Down in the lists of Find and Replace, the Plugin Manager, Point
//! Group Properties, Check Spelling, View Templates, the surface list and
//! Customize User Interface, after a click in the list. A step sends what a
//! click on the row sends.

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::list_keys::step;
use crate::ui::messages::ArrowKey;
use crate::ui::window::find_replace::{self, FindMsg};
use crate::ui::window::point_group::{self, PgTab, PointGroupMsg};
use crate::ui::window::spell_dialog::{self, SpellMsg};
use crate::ui::window::surface_list::SurfaceListMsg;
use iced::Task;

impl OpenCADStudio {
    /// Up or Down in the list of the dialog `kind`: the row above or below,
    /// in the order shown. It stops at the first and the last row.
    pub(super) fn tool_list_step(&mut self, kind: ModalKind, direction: ArrowKey) -> Task<Message> {
        let stepped = match kind {
            ModalKind::FindReplace => self.find_list_step(direction),
            ModalKind::Cui => self.cui_list_step(direction),
            #[cfg(not(target_arch = "wasm32"))]
            ModalKind::PluginManager => self.plugin_list_step(direction),
            ModalKind::PointGroup => self.point_group_list_step(direction),
            ModalKind::Spell => self.spell_list_step(direction),
            ModalKind::SurfaceList => self.surface_list_step(direction),
            ModalKind::ViewTemplates => self.view_templates_list_step(direction),
            _ => None,
        };
        stepped.unwrap_or_else(Task::none)
    }

    /// Customize User Interface: the tree, the Command List or the Keyboard
    /// Shortcuts, whichever was last clicked in. A step picks the row above
    /// or below, as a click on it does, and scrolls it into view.
    fn cui_list_step(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        use crate::ui::kit::reveal_picked;
        use crate::ui::window::cui_editor::{tree, KeyList, Msg};
        let state = self.cui_editor.as_ref()?;
        // An open dialog or menu keeps the keys.
        if state.dialog.is_some() || state.tree_menu.is_some() {
            return None;
        }
        let list = state.list_keys?;
        let (press, scroll) = match list {
            KeyList::Keys => {
                // A key being captured takes every key, arrows too.
                let editor = &self.shortcut_editor;
                if editor.shortcut_capture_row.is_some() || editor.shortcut_reset_confirm {
                    return None;
                }
                let rows = crate::ui::window::shortcuts::visible_rows(
                    &editor.shortcut_editor_rows,
                    &editor.shortcut_filter,
                    editor.shortcut_pending_add,
                );
                let at = state
                    .keys_selected
                    .and_then(|picked| rows.iter().position(|row| *row == picked));
                let to = step(at, rows.len(), 1, direction)?;
                let press = Message::Cui(crate::ui::cui::Msg::Editor(Box::new(Msg::SelectKey(rows[to]))));
                (
                    press,
                    reveal_picked(crate::ui::window::shortcuts::PAGE_LIST_ID),
                )
            }
            KeyList::Tree | KeyList::Commands => {
                let forward = matches!(direction, ArrowKey::Down);
                let (press, to, count) = state.key_rows(list)?.step(forward)?;
                let scroll = match list {
                    KeyList::Commands => command_list_show(state.list_view, to, count),
                    _ => reveal_picked(tree::TREE_ID),
                };
                (press, scroll)
            }
        };
        let picked = self.update_cui_editor(Msg::Keyed(list, Box::new(press)));
        // A key picks as a press does, but no button is held to drag with.
        if let Some(state) = self.cui_editor.as_mut() {
            state.drag = None;
            state.drag_at = None;
        }
        Some(Task::batch([picked, scroll]))
    }

    fn spell_list_step(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let state = self.spell.as_mut().filter(|s| s.list_keys.active)?;
        let words = &state.suggestions;
        let at = words.iter().position(|word| *word == state.replacement);
        let to = step(at, words.len(), 1, direction)?;
        let word = words[to].clone();
        let scroll = state
            .list_keys
            .show_row(spell_dialog::list_id(), to, words.len());
        Some(Task::batch([
            self.update_spell(SpellMsg::Suggestion(word)),
            scroll,
        ]))
    }

    /// A step shows the match in the drawing, as a click does.
    fn find_list_step(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let state = &mut self.dialogs.find_replace;
        if !state.list_keys.active || state.busy() {
            return None;
        }
        let at = state
            .current_match
            .and_then(|key| state.results.iter().position(|r| r.key == key));
        let count = state.results.len();
        let to = step(at, count, 1, direction)?;
        let scroll = state.list_keys.show_row(find_replace::list_id(), to, count);
        // No held key: an arrow leaves one row highlighted.
        let shown = self.on_find_message(FindMsg::Row(to, Some((false, false))));
        Some(Task::batch([shown, scroll]))
    }

    fn surface_list_step(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let state = self.surface_list.as_ref().filter(|s| s.list_keys.active)?;
        let to = step(Some(state.picked), state.names.len(), 1, direction)?;
        Some(self.on_surface_list(SurfaceListMsg::Pick(to)))
    }

    fn point_group_list_step(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let state = self.point_ui.point_tools.point_group.as_mut()?;
        let (message, scroll) = match state.tab {
            PgTab::QueryBuilder
                if state.row_keys.active && state.modify_query && !state.frozen() =>
            {
                let count = state.rows.len();
                let to = step(state.row, count, 1, direction)?;
                // The titles scroll with the rows, as the first row.
                let scroll = state
                    .row_keys
                    .show_row(point_group::rows_id(), to + 1, count + 1);
                (PointGroupMsg::SelectRow(to), scroll)
            }
            PgTab::PointList if state.list.list_keys.active => {
                let members = state.members();
                let rows = state.list.rows(&state.points, &members);
                let at = state
                    .list
                    .picked
                    .and_then(|number| rows.iter().position(|p| p.number == number));
                let count = rows.len();
                let to = step(at, count, 1, direction)?;
                let number = rows[to].number;
                let scroll = state
                    .list
                    .list_keys
                    .show_row(point_group::point_list_id(), to, count);
                (PointGroupMsg::ListPick(number), scroll)
            }
            _ => return None,
        };
        Some(Task::batch([self.on_point_group(message), scroll]))
    }

    /// A step reads the plugin's README, as a click does: once for each
    /// plugin, unless the read failed.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_list_step(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        use crate::ui::messages::PluginMsg;
        use crate::ui::window::plugin_manager;
        if !self.plugins.plugin_list_keys.active {
            return None;
        }
        let mut repos: Vec<String> = Vec::new();
        for entry in plugin_manager::catalog(
            &self.plugin_ui.disabled_plugins,
            &self.plugin_ui.external_plugins,
            &self.plugin_ui.loaded_plugin_ids,
            &self.plugins.plugin_load_errors,
            &self.plugin_market(),
        ) {
            // Two packages of one repository light together: one stop.
            repos.extend(entry.repository.filter(|repo| !repos.contains(repo)));
        }
        let at = self
            .plugin_ui
            .selected_plugin_repo
            .as_ref()
            .and_then(|selected| repos.iter().position(|repo| repo == selected));
        let repo = repos.swap_remove(step(at, repos.len(), 1, direction)?);
        let scroll = plugin_manager::show_card(&repo);
        let shown = self.update_plugin(PluginMsg::ReadmeSelect(repo));
        Some(Task::batch([shown, scroll]))
    }
}

/// Scrolls the Command List, `view` its offset and height, as little as
/// needed to show row `index` of `count`: its rows are all one height, and
/// only those in view are built, so the row is found by its place.
fn command_list_show(view: (f32, f32), index: usize, count: usize) -> Task<Message> {
    use crate::ui::style::kit_metrics::TREE_ROW_H;
    let (offset, height) = view;
    if height <= 0.0 || index >= count {
        return crate::ui::kit::reveal_picked(crate::ui::window::cui_editor::tools::LIST_ID);
    }
    let top = index as f32 * TREE_ROW_H;
    let y = if top < offset {
        top
    } else if top + TREE_ROW_H > offset + height {
        top + TREE_ROW_H - height
    } else {
        return Task::none();
    };
    iced::widget::operation::scroll_to(
        iced::widget::Id::new(crate::ui::window::cui_editor::tools::LIST_ID),
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(y),
        },
    )
}
