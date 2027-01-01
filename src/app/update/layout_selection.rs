//! Several layout tabs selected at once, and what acts on all of them.

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::LayoutMsg;

impl OpenCADStudio {
    /// A click on a layout's tab, by the rule of every list: Ctrl (Cmd on a
    /// Mac) adds or takes out one, Shift selects a range. Only a plain click
    /// opens the layout: opening each one picked would be slow.
    pub(super) fn on_layout_tab_press(&mut self, name: String) -> Task<Message> {
        let (ctrl, shift) = (self.keys.ctrl_down, self.keys.shift_down);
        let tab = &mut self.tabs[self.active_tab];
        if !ctrl && !shift {
            tab.layout_selection.reset_to(&name);
            return self.update(Message::Layout(LayoutMsg::Switch(name)));
        }
        let layouts = tab.scene.cached_layout_names();
        let paper = layouts.get(1..).unwrap_or(&[]);
        let current = &tab.scene.session.current_layout;
        if ctrl {
            tab.layout_selection.toggle(&name, paper, current);
        } else {
            tab.layout_selection.extend_to(&name, paper, current);
        }
        Task::none()
    }

    /// The menu of a tab that is not selected is for that layout alone, so
    /// the others do not stay marked beside it.
    pub(super) fn on_layout_tab_right_press(&mut self, name: &str) -> Task<Message> {
        let selection = &mut self.tabs[self.active_tab].layout_selection;
        if !selection.contains(name) {
            selection.clear();
        }
        Task::none()
    }

    /// Deletes the layouts `names` in one undo step. Model opens when the
    /// open one is among them.
    pub(super) fn delete_layouts(&mut self, mut names: Vec<String>) -> Task<Message> {
        let i = self.active_tab;
        let layouts = self.tabs[i].scene.layout_names();
        names.retain(|name| name != "Model" && layouts.contains(name));
        if names.is_empty() {
            return Task::none();
        }
        let deleting_current = names.contains(&self.tabs[i].scene.session.current_layout);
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
        // The empty layout that takes the place of them all comes first, so
        // it has none of their names: undo brings those back, and would find
        // the name marked as a layout never opened.
        if layouts[1..].iter().all(|name| names.contains(name)) {
            let free = (1..)
                .map(|n| format!("Layout{n}"))
                .find(|free| !layouts.iter().any(|name| name.eq_ignore_ascii_case(free)));
            let _ = self.tabs[i].scene.add_layout(&free.unwrap_or_default());
        }
        names.retain(|name| self.tabs[i].scene.delete_layout(name));
        self.layout_ui.layout_rename_state = None;
        let left = self.tabs[i].scene.layout_names();
        self.tabs[i].layout_selection.retain(&left);
        self.tabs[i].dirty = true;
        if let [name] = names.as_slice() {
            self.command_line
                .push_output(crate::tf!("Layout '{name}' deleted.").as_ref());
        } else {
            self.command_line
                .push_output(crate::tf!("Layouts deleted: {}", names.join(", ")).as_ref());
        }
        Task::batch([cancel_task, switch_task])
    }

    /// Copies each of the layouts `sources` under the next free name, in one
    /// undo step. The first copy opens.
    pub(super) fn copy_layouts(&mut self, mut sources: Vec<String>) -> Task<Message> {
        let i = self.active_tab;
        let layouts = self.tabs[i].scene.layout_names();
        sources.retain(|name| name != "Model" && layouts.contains(name));
        if sources.is_empty() {
            return Task::none();
        }
        let cancel_task = self.cancel_active_command_for_space_change();
        self.push_undo_snapshot(i, "LAYOUT");
        let mut copies = Vec::new();
        for source in &sources {
            let name = self.free_layout_copy_name(source);
            match self.copy_one_layout(source, &name) {
                Ok(()) => copies.push(name),
                Err(e) => self
                    .command_line
                    .push_error(crate::tf!("Failed to create layout: {e}").as_ref()),
            }
        }
        let Some(first) = copies.first().cloned() else {
            return cancel_task;
        };
        self.tabs[i].scene.populate_meshes_from_document();
        self.tabs[i].scene.bump_geometry();
        self.tabs[i].dirty = true;
        self.tabs[i].layout_selection.reset_to(&first);
        self.command_line
            .push_output(crate::tf!("Layouts copied: {}", copies.join(", ")).as_ref());
        let switch_task = self.on_layout_switch(first);
        Task::batch([cancel_task, switch_task])
    }

    /// Opens Print All with the layouts `ticked` picked, empty ones too: the
    /// user has chosen them.
    pub(super) fn open_print_all_with(&mut self, ticked: &[String]) -> Task<Message> {
        let task = self.on_print_all_open();
        for (name, picked) in &mut self.print_all.print_all_layouts {
            *picked = ticked.contains(name);
        }
        task
    }

    /// Takes out of the selection what the drawing no longer has, whoever
    /// renamed or deleted it.
    pub(in crate::app) fn drop_gone_layout_tabs(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if !tab.layout_selection.is_empty() {
                tab.layout_selection
                    .retain(&tab.scene.cached_layout_names());
            }
        }
    }
}
