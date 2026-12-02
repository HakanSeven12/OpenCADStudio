//! How the application handles `RenderMenuMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::RenderMenuMsg;

impl OpenCADStudio {
    pub(super) fn update_render_menu(&mut self, msg: RenderMenuMsg) -> Task<Message> {
        match msg {
            RenderMenuMsg::SetRenderMode(mode) => {
                self.render_menu.render_mode_menu_open = false;
                self.render_menu.render_mode_preview = None;
                self.on_set_render_mode(mode)
            }
            RenderMenuMsg::DismissRenderModeMenu => {
                self.render_menu.render_mode_menu_open = false;
                self.render_menu.render_mode_preview = None;
                Task::none()
            }
            RenderMenuMsg::PreviewRenderMode(mode) => {
                if self.render_menu.render_mode_menu_open {
                    self.render_menu.render_mode_preview = Some(mode);
                }
                Task::none()
            }
            RenderMenuMsg::SetProjection(ortho) => {
                use crate::scene::Projection;
                let proj = if ortho {
                    Projection::Orthographic
                } else {
                    Projection::Perspective
                };
                let i = self.active_tab;
                self.tabs[i].scene.set_projection_preserving_frame(proj);
                self.ribbon.set_ortho(ortho);
                self.command_line.push_output(
                    crate::t!(if ortho {
                        "Projection: Orthographic"
                    } else {
                        "Projection: Perspective"
                    })
                    .as_ref(),
                );
                Task::none()
            }
        }
    }
}
