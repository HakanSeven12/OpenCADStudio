//! How the application handles `BlockSaveAsMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::BlockSaveAsMsg;

impl OpenCADStudio {
    pub(super) fn update_block_save_as(&mut self, msg: BlockSaveAsMsg) -> Task<Message> {
        match msg {
            BlockSaveAsMsg::Name(name) => {
                let i = self.active_tab;
                let error = self.validate_block_save_as_name(i, &name).err();
                if let Some(state) = self.block_dialogs.block_save_as.as_mut() {
                    state.name = name;
                    state.error = error;
                }
                Task::none()
            }
            BlockSaveAsMsg::Apply => self.apply_block_save_as_dialog(),
        }
    }
}
