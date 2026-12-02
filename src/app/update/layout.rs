//! How the application handles `LayoutMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::LayoutMsg;

impl OpenCADStudio {
    pub(super) fn update_layout(&mut self, msg: LayoutMsg) -> Task<Message> {
        match msg {
            LayoutMsg::Settled => {
                // Restore the scene after the notice redraw.
                self.layout_ui.layout_settling = false;
                Task::none()
            }
            LayoutMsg::Switch(name) => {
                self.layout_ui.layout_list_open = false;
                self.on_layout_switch(name)
            }
            LayoutMsg::Reorder { from, to, after } => {
                let i = self.active_tab;
                if self.tabs[i].is_start {
                    return Task::none();
                }
                let mut paper: Vec<String> = self.tabs[i]
                    .scene
                    .layout_names()
                    .into_iter()
                    .skip(1)
                    .collect();
                let Some(from_index) = paper.iter().position(|name| name == &from) else {
                    return Task::none();
                };
                let Some(to_index) = paper.iter().position(|name| name == &to) else {
                    return Task::none();
                };
                let Some(insertion) =
                    reorder_insertion_index(from_index, to_index, after, paper.len())
                else {
                    return Task::none();
                };

                let moved = paper.remove(from_index);
                paper.insert(insertion, moved);
                self.push_undo_snapshot(i, "LAYOUT REORDER");
                self.tabs[i].scene.set_layout_tab_order(&paper);
                self.tabs[i].dirty = true;
                Task::none()
            }
            LayoutMsg::Create => self.on_layout_create(),
            LayoutMsg::Copy(name) => self.on_layout_copy(name),
            LayoutMsg::PageSetup(name) => {
                let switch_task = self.on_layout_switch(name);
                Task::batch([switch_task, self.on_plot_dialog_open()])
            }
            LayoutMsg::Plot(name) => {
                let switch_task = self.on_layout_switch(name);
                Task::batch([switch_task, Task::done(Message::Command("PLOT".into()))])
            }
            LayoutMsg::Delete(name) => {
                let i = self.active_tab;
                let deleting_current = self.tabs[i].scene.session.current_layout == name;
                let cancel_task = if deleting_current {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                self.push_undo_snapshot(i, "LAYOUT DEL");
                let switch_task = if deleting_current {
                    self.on_layout_switch("Model".to_string())
                } else {
                    Task::none()
                };
                if self.tabs[i].scene.delete_layout(&name) {
                    self.layout_ui.layout_rename_state = None;
                    self.command_line
                        .push_output(crate::tf!("Layout \"{name}\" silindi").as_ref());
                    self.tabs[i].dirty = true;
                }
                Task::batch([cancel_task, switch_task])
            }
            LayoutMsg::RenameStart(name) => {
                if name != "Model" {
                    self.layout_ui.layout_rename_state = Some((name.clone(), name));
                    // Focus the inline field so the user types into it
                    // directly instead of the command line (issue #86).
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::statusbar::LAYOUT_RENAME_INPUT_ID,
                    ));
                }
                Task::none()
            }
            LayoutMsg::RenameEdit(val) => {
                if let Some((orig, _)) = &self.layout_ui.layout_rename_state {
                    let orig = orig.clone();
                    self.layout_ui.layout_rename_state = Some((orig, val));
                }
                Task::none()
            }
            LayoutMsg::RenameCommit => self.on_layout_rename_commit(),
            LayoutMsg::RenameCancel => {
                self.layout_ui.layout_rename_state = None;
                Task::none()
            }
        }
    }
}
