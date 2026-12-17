//! The surface list window of the Create Points > Surface commands: Enter at
//! their surface prompt opens it; OK answers the prompt with the surface
//! picked, Cancel ends the command (measured).

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::ui::window::surface_list::{SurfaceList, SurfaceListMsg};

impl OpenCADStudio {
    /// A drawing that opens with a large surface asks whether to draw its
    /// large surfaces with less detail (measured: from about 272 000 grid
    /// nodes or 256 000 TIN vertices).
    pub(in crate::app) fn ask_surface_detail(&mut self) {
        if self.surface_detail_dont_ask || self.active_modal.is_some() || self.scripts.script_running {
            return;
        }
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let surfaces = crate::entities::civil::large_surfaces(doc);
        if surfaces.is_empty() {
            return;
        }
        self.surface_detail = Some(crate::ui::window::surface_detail::SurfaceDetail { surfaces, dont_ask: false });
        self.active_modal = Some(crate::app::ModalKind::SurfaceDetail);
    }

    pub(in crate::app) fn on_surface_detail(&mut self, message: crate::ui::window::surface_detail::SurfaceDetailMsg) -> Task<Message> {
        use crate::ui::window::surface_detail::SurfaceDetailMsg as M;
        match message {
            M::DontAsk(on) => {
                if let Some(s) = self.surface_detail.as_mut() {
                    s.dont_ask = on;
                }
            }
            M::Reduce | M::Keep => {
                let Some(state) = self.surface_detail.take() else { return Task::none() };
                self.surface_detail_dont_ask = state.dont_ask;
                self.close_active_modal();
                let i = self.active_tab;
                let changed = crate::entities::civil::set_large_surfaces_less_detail(&mut self.tabs[i].scene.session.document, matches!(message, M::Reduce));
                let changed: Vec<_> = changed.into_iter().map(|h| (h, crate::scene::ChangeKind::Modified)).collect();
                self.tabs[i].scene.bump_entities(&changed);
            }
        }
        Task::none()
    }

    /// After a command result: a command at its surface list prompt opens
    /// the window, with the surface it shows picked.
    pub(in crate::app) fn open_surface_list_if_asked(&mut self) {
        if self.active_modal.is_some() || self.script_answers() {
            return;
        }
        let i = self.active_tab;
        let Some((names, picked)) = self.tabs[i].active_cmd.as_ref().and_then(|c| c.host_display().and_then(|c| c.surface_list())) else {
            return;
        };
        self.surface_list = Some(SurfaceList {
            names,
            picked,
            clouds: None,
            list_keys: Default::default(),
        });
        self.active_modal = Some(crate::app::ModalKind::SurfaceList);
    }

    pub(in crate::app) fn on_surface_list(&mut self, message: SurfaceListMsg) -> Task<Message> {
        match message {
            SurfaceListMsg::Pick(k) => {
                if let Some(state) = self.surface_list.as_mut() {
                    state.picked = k;
                    state.list_keys.active = true;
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
