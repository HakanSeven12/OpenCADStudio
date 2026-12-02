//! How the application handles `SelectionCycleMsg`, the messages of `crate::ui::popup::cycle_popup`.

use super::*;
use crate::ui::popup::cycle_popup::SelectionCycleMsg;

impl OpenCADStudio {
    pub(super) fn update_selection_cycle(&mut self, msg: SelectionCycleMsg) -> Task<Message> {
        match msg {
            SelectionCycleMsg::Select(handle) => {
                let Some(cycle) = self.selection_ui.cycle_candidates.take() else {
                    return Task::none();
                };
                let i = self.active_tab;
                if cycle.tab_id != self.tabs[i].id || !cycle.handles.contains(&handle) {
                    return Task::none();
                }
                self.tabs[i].scene.set_hover_highlight(None);
                if let Some((shift, remove)) = cycle.modifiers {
                    if !self.commit_point_selection(i, handle, shift, remove) {
                        return Task::none();
                    }
                    self.quick_properties_anchor = cycle.point;
                    if self.tabs[i]
                        .active_cmd
                        .as_ref()
                        .is_some_and(|cmd| cmd.selection_gathering().map_or(false, |cap| cap.is_selection_gathering()))
                    {
                        let handles = self.tabs[i]
                            .scene
                            .selected_entities()
                            .into_iter()
                            .map(|(handle, _)| handle)
                            .collect();
                        return self
                            .feed_command(crate::command::StepInput::SelectionComplete(handles));
                    }
                } else {
                    self.tabs[i].scene.select_entity(handle, false);
                    self.tabs[i].scene.expand_selection_for_groups(&[handle]);
                    self.queue_properties_refresh(i);
                    self.quick_properties_anchor = cycle.point;
                }
                Task::none()
            }
            SelectionCycleMsg::Hover(handle) => {
                let i = self.active_tab;
                self.tabs[i].scene.set_hover_highlight(handle);
                Task::none()
            }
            SelectionCycleMsg::HoverExit(handle) => {
                // Only clear if another row hasn't already taken the highlight;
                // enter/exit can fire out of order when moving between rows.
                let i = self.active_tab;
                if self.tabs[i].scene.highlights.hover_highlight == Some(handle) {
                    self.tabs[i].scene.set_hover_highlight(None);
                }
                Task::none()
            }
            SelectionCycleMsg::Cancel => {
                self.selection_ui.cycle_candidates = None;
                self.tabs[self.active_tab].scene.set_hover_highlight(None);
                Task::none()
            }
        }
    }
}
