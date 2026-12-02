//! How the application handles `VisualStylesMsg`, the messages of `crate::ui::window::visual_styles`.

use super::*;
use crate::ui::window::visual_styles::VisualStylesMsg;

impl OpenCADStudio {
    pub(super) fn update_visual_styles(&mut self, msg: VisualStylesMsg) -> Task<Message> {
        match msg {
            VisualStylesMsg::CreaseInput(value) => {
                if let Some(crease) = &mut self.dialogs.visual_styles_crease {
                    *crease = value;
                }
                Task::none()
            }
            VisualStylesMsg::CreaseApply => {
                let Some(value) = self.dialogs.visual_styles_crease.clone() else {
                    return Task::none();
                };
                let task =
                    self.run_one_command_line(&format!("SETVAR VSEDGESMOOTH {}", value.trim()));
                // A refused value goes back to the one in force.
                self.dialogs.visual_styles_crease = Some(self.theme.model_space.edge_smooth.to_string());
                task
            }
            VisualStylesMsg::OccludedEdges(on) => {
                self.run_one_command_line(&format!("SETVAR VSOCCLUDEDEDGES {}", u8::from(on)))
            }
        }
    }
}
