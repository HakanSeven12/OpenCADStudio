//! How the application handles `BlockCycleMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::BlockCycleMsg;

impl OpenCADStudio {
    pub(super) fn update_block_cycle(&mut self, msg: BlockCycleMsg) -> Task<Message> {
        match msg {
            BlockCycleMsg::Select(index) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    if index < state.rows.len() {
                        state.selected = Some(index);
                    }
                }
                Task::none()
            }
            BlockCycleMsg::Enable(index, enabled) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    if let Some(row) = state.rows.get_mut(index) {
                        row.enabled = enabled;
                        state.selected = Some(index);
                    }
                    state.error = None;
                }
                Task::none()
            }
            BlockCycleMsg::Move(index, up) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    let target = if up {
                        index.checked_sub(1)
                    } else {
                        index.checked_add(1)
                    };
                    if let Some(target) = target
                        .filter(|target| *target < state.rows.len() && index < state.rows.len())
                    {
                        state.rows.swap(index, target);
                        state.selected = state.selected.map(|selected| {
                            if selected == index {
                                target
                            } else if selected == target {
                                index
                            } else {
                                selected
                            }
                        });
                        state.error = None;
                    }
                }
                Task::none()
            }
            BlockCycleMsg::Apply => self.apply_block_cycle_order(),
        }
    }
}
