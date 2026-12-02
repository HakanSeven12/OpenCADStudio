//! How the application handles `ViewCubeMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ViewCubeMsg;

impl OpenCADStudio {
    pub(super) fn update_view_cube(&mut self, msg: ViewCubeMsg) -> Task<Message> {
        match msg {
            // ── Cursor / viewport messages ─────────────────────────────────
            ViewCubeMsg::CursorMoved(p, viewport) => self.on_cursor_moved(p, viewport),
            ViewCubeMsg::Snap(region) => self.on_view_cube_snap(region),
            ViewCubeMsg::SnapWorld(region) => self.on_view_cube_snap_world(region),
            ViewCubeMsg::Home => {
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                let r_ucs = self.tabs[i].scene.viewcube_ucs_mat();
                if self.tabs[i].scene.session.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.home_view(r_ucs));
                } else {
                    self.tabs[i].scene.view_state.camera.borrow_mut().home_view(r_ucs);
                }
                self.tabs[i].scene.epochs.camera_generation += 1;
                self.command_line
                    .push_output(crate::t!("View: Home").as_ref());
                Task::none()
            }
            ViewCubeMsg::Roll(cw) => {
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                let ang = if cw {
                    std::f32::consts::FRAC_PI_2
                } else {
                    -std::f32::consts::FRAC_PI_2
                };
                if self.tabs[i].scene.session.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.roll_by(ang));
                } else {
                    self.tabs[i].scene.view_state.camera.borrow_mut().roll_by(ang);
                }
                self.tabs[i].scene.epochs.camera_generation += 1;
                Task::none()
            }
            ViewCubeMsg::Nudge(dir) => {
                use crate::scene::NudgeDir;
                let (horizontal, positive) = match dir {
                    NudgeDir::Up => (false, false),
                    NudgeDir::Down => (false, true),
                    NudgeDir::Left => (true, false),
                    NudgeDir::Right => (true, true),
                };
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                if self.tabs[i].scene.session.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.nudge_90(horizontal, positive));
                } else {
                    self.tabs[i]
                        .scene
                        .view_state.camera
                        .borrow_mut()
                        .nudge_90(horizontal, positive);
                }
                self.tabs[i].scene.epochs.camera_generation += 1;
                Task::none()
            }
            ViewCubeMsg::SetViewcubeUcs(name) => {
                let i = self.active_tab;
                let mut changed = false;
                if name.is_empty() || name == "WCS" {
                    self.tabs[i].active_ucs = None;
                    self.command_line
                        .push_output(crate::t!("UCS: World").as_ref());
                    changed = true;
                } else if let Some(named) = self.tabs[i].scene.session.document.ucss.get(&name).cloned() {
                    self.tabs[i].active_ucs = Some(named);
                    self.command_line
                        .push_output(crate::tf!("UCS: {}", name).as_ref());
                    changed = true;
                }
                if changed {
                    self.commit_active_ucs_change(i, "UCS");
                    self.tabs[i].scene.epochs.camera_generation += 1;
                }
                Task::none()
            }
        }
    }
}
