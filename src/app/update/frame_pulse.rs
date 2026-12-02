//! How the application handles `FramePulseMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::FramePulseMsg;

impl OpenCADStudio {
    pub(super) fn update_frame_pulse(&mut self, msg: FramePulseMsg) -> Task<Message> {
        match msg {
            FramePulseMsg::HoverDwellTick => self.on_hover_dwell_tick(),
            FramePulseMsg::MoveCoalesceTick => self.on_move_coalesce_tick(),
            FramePulseMsg::BoxPreviewTick => self.on_box_preview_tick(),
            FramePulseMsg::PropertiesRefreshTick => self.on_properties_refresh_tick(),
            FramePulseMsg::QSelectInputTick => self.on_qselect_input_tick(),
        }
    }
}
