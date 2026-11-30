//! How the application handles `MLeaderMsg`, the messages of `crate::ui::style::mleaderstyle`.

use super::*;
use crate::ui::style::mleaderstyle::MLeaderMsg;

impl OpenCADStudio {
    pub(super) fn update_m_leader(&mut self, msg: MLeaderMsg) -> Task<Message> {
        match msg {
            MLeaderMsg::StyleDialogOpen => self.on_mleader_style_dialog_open(),
            MLeaderMsg::StyleEdit { field, value } => {
                self.mls_mark_dirty();
                self.on_mleader_style_edit(field, value)
            }
            MLeaderMsg::StyleToggle(field) => {
                self.mls_mark_dirty();
                self.on_mleader_style_toggle(field)
            }
            MLeaderMsg::ColorMore(field) => {
                self.mleader_style_dialog.mls_color_open = if self.mleader_style_dialog.mls_color_open == Some(field) {
                    None
                } else {
                    Some(field)
                };
                Task::none()
            }
            MLeaderMsg::StyleSetEnum { field, value } => {
                self.mls_mark_dirty();
                self.on_mleader_style_set_enum(field, value)
            }
            MLeaderMsg::StyleLineWeightChanged(line_weight) => {
                self.mls_mark_dirty();
                self.mleader_style_dialog.mls_color_open = None;
                let i = self.active_tab;
                if let Some(s) = self.mleaderstyle_mut(i) {
                    s.line_weight = line_weight;
                }
                Task::none()
            }
            MLeaderMsg::StyleSetHandle { field, value } => {
                self.mls_mark_dirty();
                self.on_mleader_style_set_handle(field, value)
            }
        }
    }
}
