//! How the application handles `LayoutManagerMsg`, the messages of `crate::ui::window::layout_manager`.

use super::*;
use crate::ui::window::layout_manager::LayoutManagerMsg;

impl OpenCADStudio {
    pub(super) fn update_layout_manager(&mut self, msg: LayoutManagerMsg) -> Task<Message> {
        match msg {
            LayoutManagerMsg::Open => {
                let i = self.active_tab;
                if self.tabs[i].is_start {
                    self.command_line.push_info(
                        crate::t!("Open or create a drawing to manage layouts.").as_ref(),
                    );
                    return Task::none();
                }
                let current = self.tabs[i].scene.session.current_layout.clone();
                self.layout_ui.layout_manager_selected = current.clone();
                self.layout_ui.layout_manager_rename_buf = if current == "Model" {
                    String::new()
                } else {
                    current
                };
                self.active_modal = Some(super::super::ModalKind::LayoutManager);
                Task::none()
            }
            LayoutManagerMsg::Close => {
                self.close_active_modal();
                Task::none()
            }
            LayoutManagerMsg::Select(name) => {
                self.layout_ui.layout_manager_rename_buf = if name == "Model" {
                    String::new()
                } else {
                    name.clone()
                };
                self.layout_ui.layout_manager_selected = name;
                Task::none()
            }
            LayoutManagerMsg::RenameBuf(s) => {
                self.layout_ui.layout_manager_rename_buf = s;
                Task::none()
            }
            LayoutManagerMsg::RenameCommit => {
                let i = self.active_tab;
                let old_name = self.layout_ui.layout_manager_selected.clone();
                let new_name = self.layout_ui.layout_manager_rename_buf.trim().to_string();
                if old_name == "Model" {
                    self.command_line
                        .push_error(crate::t!("Cannot rename the Model layout.").as_ref());
                } else if new_name.is_empty() {
                    self.command_line
                        .push_error(crate::t!("Layout name cannot be empty.").as_ref());
                } else if new_name == old_name {
                    // no-op
                } else {
                    self.push_undo_snapshot(i, "LAYOUT RENAME");
                    self.tabs[i].scene.rename_layout(&old_name, &new_name);
                    if self.tabs[i].scene.session.current_layout == old_name {
                        self.tabs[i].scene.set_current_layout(new_name.clone());
                    }
                    self.layout_ui.layout_manager_selected = new_name.clone();
                    self.tabs[i].dirty = true;
                    self.command_line.push_output(
                        crate::tf!("Layout renamed: '{old_name}' → '{new_name}'").as_ref(),
                    );
                }
                Task::none()
            }
            LayoutManagerMsg::New => {
                let i = self.active_tab;
                if self.tabs[i].is_start {
                    self.command_line
                        .push_info(crate::t!("Open or create a drawing to add a layout.").as_ref());
                    return Task::none();
                }
                let existing = self.tabs[i].scene.layout_names();
                let n = (1usize..)
                    .find(|n| !existing.contains(&format!("Layout{n}")))
                    .unwrap_or(1);
                let name = format!("Layout{n}");
                self.push_undo_snapshot(i, "LAYOUT NEW");
                match self.tabs[i].scene.add_layout(&name) {
                    Ok(_) => {
                        self.tabs[i].dirty = true;
                        self.layout_ui.layout_manager_selected = name.clone();
                        self.layout_ui.layout_manager_rename_buf = name.clone();
                        self.command_line
                            .push_output(crate::tf!("Layout '{name}' created.").as_ref());
                    }
                    Err(e) => self
                        .command_line
                        .push_error(crate::tf!("LAYOUT: {e}").as_ref()),
                }
                Task::none()
            }
            LayoutManagerMsg::Delete => {
                let i = self.active_tab;
                let name = self.layout_ui.layout_manager_selected.clone();
                if name == "Model" {
                    self.command_line
                        .push_error(crate::t!("Cannot delete the Model layout.").as_ref());
                    Task::none()
                } else {
                    let deleting_current = self.tabs[i].scene.session.current_layout == name;
                    let cancel_task = if deleting_current {
                        self.cancel_active_command_for_space_change()
                    } else {
                        Task::none()
                    };
                    self.push_undo_snapshot(i, "LAYOUT DELETE");
                    let switch_task = if deleting_current {
                        self.on_layout_switch("Model".to_string())
                    } else {
                        Task::none()
                    };
                    self.tabs[i].scene.delete_layout(&name);
                    self.tabs[i].dirty = true;
                    self.layout_ui.layout_manager_selected = "Model".to_string();
                    self.layout_ui.layout_manager_rename_buf = String::new();
                    self.command_line
                        .push_output(crate::tf!("Layout '{name}' deleted.").as_ref());
                    Task::batch([cancel_task, switch_task])
                }
            }
            LayoutManagerMsg::MoveLeft => {
                let i = self.active_tab;
                let name = self.layout_ui.layout_manager_selected.clone();
                if name == "Model" {
                    return Task::none();
                }
                let names = self.tabs[i].scene.layout_names();
                // Find position among paper layouts only.
                let paper: Vec<&str> = names.iter().skip(1).map(|s| s.as_str()).collect();
                if let Some(pos) = paper.iter().position(|&n| n == name) {
                    if pos > 0 {
                        self.push_undo_snapshot(i, "LAYOUT REORDER");
                        self.tabs[i].scene.swap_layout_order(&name, paper[pos - 1]);
                        self.tabs[i].dirty = true;
                    }
                }
                Task::none()
            }
            LayoutManagerMsg::MoveRight => {
                let i = self.active_tab;
                let name = self.layout_ui.layout_manager_selected.clone();
                if name == "Model" {
                    return Task::none();
                }
                let names = self.tabs[i].scene.layout_names();
                let paper: Vec<&str> = names.iter().skip(1).map(|s| s.as_str()).collect();
                if let Some(pos) = paper.iter().position(|&n| n == name) {
                    if pos + 1 < paper.len() {
                        self.push_undo_snapshot(i, "LAYOUT REORDER");
                        self.tabs[i].scene.swap_layout_order(&name, paper[pos + 1]);
                        self.tabs[i].dirty = true;
                    }
                }
                Task::none()
            }
            LayoutManagerMsg::SetCurrent => {
                let name = self.layout_ui.layout_manager_selected.clone();
                let task = self.on_layout_switch(name.clone());
                if self.tabs[self.active_tab].scene.session.current_layout == name {
                    self.command_line
                        .push_output(crate::tf!("Switched to layout '{name}'.").as_ref());
                }
                task
            }
        }
    }
}
