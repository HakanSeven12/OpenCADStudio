//! Up and Down in the lists of the block and attribute dialogs: the Block
//! Attribute Manager, the Enhanced Attribute Editor, the grip cycle order,
//! the visibility states and the block list of BEDIT.

use super::*;
use crate::app::ModalKind;
use crate::ui::list_keys::{step, ListKeys};
use crate::ui::messages::{BlockCycleMsg, BlockEditMsg, BlockWindowsMsg};
use crate::ui::window::attman_dialog::{self, AttManMsg};
use crate::ui::window::attribute_editor::{self, AttrMsg, AttrTab};
use crate::ui::window::{block_cycle_order, block_edit_picker, block_visibility};

/// The list of an open dialog, in the order it shows its rows.
struct BlockList<'a> {
    keys: &'a mut ListKeys,
    id: iced::widget::Id,
    selected: Option<usize>,
    len: usize,
    /// Rows above the first entry that scroll with the list.
    header: usize,
}

impl OpenCADStudio {
    /// Up or Down in the list of the open block or attribute dialog: the row
    /// above or below, as a click on it, kept in view. It stops at the ends.
    pub(super) fn block_list_step(&mut self, direction: ArrowKey) -> Task<Message> {
        let Some(list) = self.block_list().filter(|list| list.keys.active) else {
            return Task::none();
        };
        let Some(to) = step(list.selected, list.len, 1, direction) else {
            return Task::none();
        };
        let Some(click) = self.block_list_click(to) else {
            return Task::none();
        };
        let selected = self.update(click);
        // A refused click leaves the list where it is.
        let Some(list) = self.block_list().filter(|list| list.selected == Some(to)) else {
            return selected;
        };
        let shown = list
            .keys
            .show_row(list.id, to + list.header, list.len + list.header);
        Task::batch([selected, shown])
    }

    /// The list of the open dialog; `None` while it shows no list.
    fn block_list(&mut self) -> Option<BlockList<'_>> {
        match self.active_modal? {
            ModalKind::AttMan => {
                let state = self.attribute_dialogs.attman.as_mut()?;
                Some(BlockList {
                    keys: &mut state.list_keys,
                    id: attman_dialog::list_id(),
                    selected: state.selected,
                    len: state.rows.len(),
                    header: 0,
                })
            }
            ModalKind::AttributeEditor => {
                let editor = &mut self.attribute_editor;
                // The other tabs, and the question before Select block, take
                // the list's place.
                if editor.attr_editor_tab != AttrTab::Attribute || editor.attr_editor_asking {
                    return None;
                }
                Some(BlockList {
                    keys: &mut editor.attr_editor_list_keys,
                    id: attribute_editor::list_id(),
                    selected: Some(editor.attr_editor_selected),
                    len: editor.attr_editor_rows.len(),
                    header: 0,
                })
            }
            ModalKind::BlockCycleOrder => {
                let state = self.block_dialogs.block_cycle_order.as_mut()?;
                Some(BlockList {
                    keys: &mut state.list_keys,
                    id: block_cycle_order::list_id(),
                    selected: state.selected,
                    len: state.rows.len(),
                    header: 1,
                })
            }
            ModalKind::BlockVisibility => {
                let state = self.block_dialogs.block_visibility.as_mut()?;
                Some(BlockList {
                    keys: &mut state.list_keys,
                    id: block_visibility::list_id(),
                    selected: Some(state.selected),
                    len: state.edited.states.len(),
                    header: 0,
                })
            }
            ModalKind::BlockEditPicker => {
                let state = self.block_dialogs.block_edit_picker.as_mut()?;
                Some(BlockList {
                    selected: state.selected(),
                    len: state.existing_names.len(),
                    keys: &mut state.list_keys,
                    id: block_edit_picker::list_id(),
                    header: 0,
                })
            }
            _ => None,
        }
    }

    /// The message a click on row `index` of the open dialog's list sends.
    fn block_list_click(&self, index: usize) -> Option<Message> {
        Some(match self.active_modal? {
            ModalKind::AttMan => Message::AttMan(AttManMsg::Select(index)),
            ModalKind::AttributeEditor => Message::Attr(AttrMsg::EditorSelect(index)),
            ModalKind::BlockCycleOrder => Message::BlockCycle(BlockCycleMsg::Select(index)),
            ModalKind::BlockVisibility => Message::BlockWindows(BlockWindowsMsg::Visibility(
                block_visibility::Action::Select(index),
            )),
            ModalKind::BlockEditPicker => {
                let state = self.block_dialogs.block_edit_picker.as_ref()?;
                let name = state.existing_names.get(index)?.clone();
                Message::BlockEdit(BlockEditMsg::PickerSelect(name))
            }
            _ => return None,
        })
    }
}
