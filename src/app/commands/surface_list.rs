//! The surface list window of the Create Points > Surface commands: Enter at
//! their surface prompt opens it; OK answers the prompt with the surface
//! picked, Cancel ends the command (measured).

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::ui::window::surface_list::{SurfaceList, SurfaceListMsg};

impl OpenCADStudio {
    /// After a command result: a command at its surface list prompt opens
    /// the window, with the surface it shows picked.
    pub(in crate::app) fn open_surface_list_if_asked(&mut self) {
        if self.active_modal.is_some() || self.scripts.script_running {
            return;
        }
        let i = self.active_tab;
        let Some((names, picked)) = self.tabs[i].active_cmd.as_ref().and_then(|c| c.host_display().and_then(|c| c.surface_list())) else {
            return;
        };
        self.surface_list = Some(SurfaceList { names, picked, clouds: None });
        self.active_modal = Some(crate::app::ModalKind::SurfaceList);
    }

    pub(in crate::app) fn on_surface_list(&mut self, message: SurfaceListMsg) -> Task<Message> {
        match message {
            SurfaceListMsg::Pick(k) => {
                if let Some(state) = self.surface_list.as_mut() {
                    state.picked = k;
                }
            }
            SurfaceListMsg::Help if self.surface_list.as_ref().is_some_and(|s| s.clouds.is_some()) => {
                self.command_line.push_info(crate::t!("Lists the drawing's point clouds; the surface takes the points of the one picked.").as_ref())
            }
            SurfaceListMsg::Help => self
                .command_line
                .push_info(crate::t!("Lists the drawing's surfaces; the points take their elevation from the one picked.").as_ref()),
            // Measured: Cancel goes back to Create Surface from Point Cloud
            // without a row.
            SurfaceListMsg::Cancel => {
                self.surface_list = None;
                self.close_active_modal();
                self.active_modal = Some(crate::app::ModalKind::CreateSurface);
            }
            // Measured: "Select Point Cloud: " in the drawing, then the list
            // again with the cloud picked.
            SurfaceListMsg::FromDrawing if self.surface_list.as_ref().is_some_and(|s| s.clouds.is_some()) => {
                self.surface_list = None;
                self.close_active_modal();
                self.start_cloud_list_pick();
            }
            // The window steps aside for a pick in the drawing; it comes
            // back with the surface picked (measured).
            SurfaceListMsg::FromDrawing => {
                if self.surface_list.take().is_some() {
                    self.close_active_modal();
                    return self.feed_active_cmd(crate::modules::civil::point_surface::PICK_SURFACE);
                }
            }
            SurfaceListMsg::Ok => {
                let Some(state) = self.surface_list.take() else { return Task::none() };
                self.close_active_modal();
                if let Some(clouds) = &state.clouds {
                    if let Some(h) = clouds.get(state.picked) {
                        self.cloud_area_picked(&format!("add cloud {h:X}"));
                    }
                    return Task::none();
                }
                if let Some(name) = state.names.get(state.picked) {
                    return self.feed_active_cmd(name);
                }
            }
        }
        Task::none()
    }
}
