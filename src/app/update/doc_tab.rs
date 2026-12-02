//! How the application handles `DocTabMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::DocTabMsg;
use crate::ui::messages::TabMsg;

impl OpenCADStudio {
    pub(super) fn update_doc_tab(&mut self, msg: DocTabMsg) -> Task<Message> {
        match msg {
            DocTabMsg::Hover(index) => {
                let index = index.filter(|&idx| idx < self.tabs.len());
                if index == self.doc_tabs_ui.hovered_doc_tab {
                    return Task::none();
                }
                self.doc_tabs_ui.hovered_doc_tab = index;
                self.doc_tabs_ui.doc_tab_hover_gen = self.doc_tabs_ui.doc_tab_hover_gen.wrapping_add(1);
                // Another tab's rest closes the open list; leaving for the
                // list itself keeps it.
                if index.is_some() && index != self.doc_tabs_ui.doc_tab_layouts {
                    self.doc_tabs_ui.doc_tab_layouts = None;
                }
                match index {
                    // Not while a menu is open.
                    Some(idx) if !self.doc_tabs_ui.doc_tab_menu => {
                        let gen = self.doc_tabs_ui.doc_tab_hover_gen;
                        let delay = std::time::Duration::from_millis(
                            crate::ui::style::kit_metrics::TAB_HOVER_MS,
                        );
                        Task::perform(rest(delay), move |_| {
                            Message::DocTab(DocTabMsg::LayoutsSettled(idx, gen))
                        })
                    }
                    _ => Task::none(),
                }
            }
            DocTabMsg::LayoutsSettled(idx, gen) => {
                if gen == self.doc_tabs_ui.doc_tab_hover_gen
                    && self.doc_tabs_ui.hovered_doc_tab == Some(idx)
                    && !self.doc_tabs_ui.doc_tab_menu
                {
                    self.doc_tabs_ui.doc_tab_layouts = Some(idx);
                }
                Task::none()
            }
            DocTabMsg::LayoutsClose => {
                self.doc_tabs_ui.doc_tab_layouts = None;
                Task::none()
            }
            DocTabMsg::Layout(idx, layout) => {
                self.doc_tabs_ui.doc_tab_layouts = None;
                if idx >= self.tabs.len() {
                    return Task::none();
                }
                let switch = if idx == self.active_tab {
                    Task::none()
                } else {
                    self.update(Message::Tab(TabMsg::Switch(idx)))
                };
                // The switch can be refused (a recovery prompt is open); the
                // layout belongs to that tab, not to the one still active.
                if self.active_tab != idx {
                    return switch;
                }
                let layout = if self.tabs[self.active_tab].scene.session.current_layout == layout {
                    Task::none()
                } else {
                    self.update(Message::Layout(LayoutMsg::Switch(layout)))
                };
                Task::batch([switch, layout])
            }
            DocTabMsg::Menu(open, pick) => {
                self.doc_tabs_ui.doc_tab_menu = open;
                self.doc_tabs_ui.doc_tab_layouts = None;
                match pick {
                    Some(idx) if idx < self.tabs.len() && idx != self.active_tab => {
                        self.update(Message::Tab(TabMsg::Switch(idx)))
                    }
                    _ => Task::none(),
                }
            }
            DocTabMsg::SaveAll => self.dispatch_command("SAVEALL"),
            // Both close-* variants resolve ids against the live tab list at
            // handling time (like `TabClose` above), so a batch that closed
            // tabs earlier cannot leave them stale.
            DocTabMsg::CloseAll => {
                let ids = self
                    .tabs
                    .iter()
                    .filter(|tab| !tab.is_start)
                    .map(|tab| tab.id)
                    .collect();
                self.begin_tab_close_queue(ids)
            }
            DocTabMsg::CloseOthers(idx) => {
                let Some(keep_id) = self.tabs.get(idx).filter(|tab| !tab.is_start).map(|t| t.id)
                else {
                    return Task::none();
                };
                let switch = self.update(Message::Tab(TabMsg::Switch(idx)));
                let ids = self
                    .tabs
                    .iter()
                    .filter(|tab| !tab.is_start && tab.id != keep_id)
                    .map(|tab| tab.id)
                    .collect();
                Task::batch([switch, self.begin_tab_close_queue(ids)])
            }
            DocTabMsg::CopyFullPath(idx) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let Some(path) = self.tabs.get(idx).and_then(|tab| tab.current_path.clone())
                    else {
                        self.command_line.push_error(
                            crate::t!("Save the drawing before copying its file path.").as_ref(),
                        );
                        return Task::none();
                    };
                    let full_path = path.canonicalize().unwrap_or_else(|_| {
                        if path.is_absolute() {
                            path
                        } else {
                            std::env::current_dir()
                                .map(|dir| dir.join(&path))
                                .unwrap_or(path)
                        }
                    });
                    self.command_line
                        .push_output(crate::tf!("Copied path: {}", full_path.display()).as_ref());
                    iced::clipboard::write(full_path.to_string_lossy().into_owned()).discard()
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = idx;
                    self.command_line.push_error(
                        crate::t!("Full file paths are unavailable in the web application.")
                            .as_ref(),
                    );
                    Task::none()
                }
            }
            DocTabMsg::OpenFileLocation(idx) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let Some(path) = self.tabs.get(idx).and_then(|tab| tab.current_path.clone())
                    else {
                        self.command_line.push_error(
                            crate::t!("Save the drawing before opening its file location.")
                                .as_ref(),
                        );
                        return Task::none();
                    };
                    match crate::sys::reveal_in_file_manager(&path) {
                        Ok(()) => self.command_line.push_output(
                            crate::tf!("Opened file location: {}", path.display()).as_ref(),
                        ),
                        Err(error) => self.command_line.push_error(
                            crate::tf!("Could not open file location: {error}").as_ref(),
                        ),
                    }
                    Task::none()
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = idx;
                    self.command_line.push_error(
                        crate::t!("File locations are unavailable in the web application.")
                            .as_ref(),
                    );
                    Task::none()
                }
            }
        }
    }
}
