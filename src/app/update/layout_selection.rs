//! Several layout tabs selected at once, and what acts on all of them.

use iced::Task;

use crate::app::state::SetupLayouts;
use crate::app::{Message, ModalKind, OpenCADStudio};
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
            .push_output(crate::tf!("Layouts duplicated: {}", copies.join(", ")).as_ref());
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

    /// Opens the page setup of the layout `clicked`; what is set there goes
    /// to all the layouts `all`.
    pub(super) fn open_page_setup_for(
        &mut self,
        clicked: String,
        all: Vec<String>,
    ) -> Task<Message> {
        let switch_task = self.update(Message::Layout(LayoutMsg::Switch(clicked)));
        let open_task = self.on_plot_dialog_open();
        self.plot_ui.setup_layouts = Some(SetupLayouts {
            tab: self.tabs[self.active_tab].id,
            layouts: all,
            pick_starts: false,
        });
        Task::batch([switch_task, open_task])
    }

    /// The layouts that the open page setup window is for, when they are
    /// several. It stays open beside the drawing, so once a layout that is
    /// not one of them is open, it is for that one alone.
    pub(in crate::app) fn page_setup_layouts(&self) -> Vec<String> {
        let tab = &self.tabs[self.active_tab];
        match &self.plot_ui.setup_layouts {
            Some(setup)
                if setup.tab == tab.id
                    && self.dialog_open(ModalKind::Plot)
                    && !self.print_all.print_all_options
                    && setup.layouts.contains(&tab.scene.session.current_layout) =>
            {
                let layouts = tab.scene.cached_layout_names();
                layouts
                    .iter()
                    .filter(|name| setup.layouts.contains(name))
                    .cloned()
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Forgets the layouts of a page setup window that was closed, however it
    /// was. Its own Pick Window closes it too, but opens it again.
    pub(in crate::app) fn forget_closed_page_setup(&mut self) {
        let open = self.dialog_open(ModalKind::Plot);
        let picks = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.active_cmd.as_ref())
            .is_some_and(|cmd| cmd.name() == "PLOTWINDOW");
        if let Some(setup) = &mut self.plot_ui.setup_layouts {
            if open || picks {
                setup.pick_starts = false;
            } else if !setup.pick_starts {
                self.plot_ui.setup_layouts = None;
            }
        }
    }

    /// Writes the page setup window into the open layout, and into the others
    /// that the window is for. Several are one undo step.
    pub(super) fn apply_page_setup_window(&mut self) {
        let current = self.tabs[self.active_tab]
            .scene
            .session
            .current_layout
            .clone();
        let mut others = self.page_setup_layouts();
        others.retain(|name| *name != current);
        if !others.is_empty() {
            self.push_undo_snapshot(self.active_tab, "PAGESETUP");
        }
        self.apply_dialog_to_layout();
        for name in &others {
            self.apply_dialog_to_named_layout(name);
            self.fit_layout_limits(name);
        }
        self.command_line
            .push_info(crate::t!("Page setup applied to the layout.").as_ref());
        if !others.is_empty() {
            let all = self.page_setup_layouts().join(", ");
            self.command_line
                .push_info(crate::tf!("Applies to: {}", all).as_ref());
        }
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
