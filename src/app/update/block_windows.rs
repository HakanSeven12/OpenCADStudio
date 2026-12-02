//! How the application handles `BlockWindowsMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::BlockWindowsMsg;

impl OpenCADStudio {
    pub(super) fn update_block_windows(&mut self, msg: BlockWindowsMsg) -> Task<Message> {
        match msg {
            BlockWindowsMsg::Visibility(action) => self.handle_block_visibility(action),
            BlockWindowsMsg::Lookup(action) => self.handle_block_lookup(action),
            BlockWindowsMsg::PropertiesTable(action) => self.handle_block_properties_table(action),
            BlockWindowsMsg::AuthoringPaletteTabSelected(tab) => {
                if self.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes) {
                    self.palettes.authoring_palette_tab = tab;
                }
                Task::none()
            }
        }
    }
}
