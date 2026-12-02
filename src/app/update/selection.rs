//! How the application handles `SelectionMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::SelectionMsg;

impl OpenCADStudio {
    pub(super) fn update_selection(&mut self, msg: SelectionMsg) -> Task<Message> {
        match msg {
            SelectionMsg::FilterSelectAll => {
                self.tabs[self.active_tab].scene.session.selection_set.selection_filter.clear();
                Task::none()
            }
            SelectionMsg::FilterClearAll => {
                let i = self.active_tab;
                let types = self.tabs[i].scene.entity_type_names_in_layout();
                let f = &mut self.tabs[i].scene.session.selection_set.selection_filter;
                for t in types.iter() {
                    f.insert(t.clone());
                }
                Task::none()
            }
            SelectionMsg::AreaToggled(enabled) => {
                self.theme.model_space.selection_area = enabled;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::OpacityChanged(opacity) => {
                self.theme.model_space.selection_opacity = opacity.clamp(0, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::WindowColorChanged(color) => {
                self.theme.model_space.selection_window_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::CrossingColorChanged(color) => {
                self.theme.model_space.selection_crossing_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::HighlightColorChanged(color) => {
                self.theme.model_space.selection_highlight_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::HighlightOpacityChanged(opacity) => {
                self.theme.model_space.selection_highlight_opacity = opacity.clamp(10, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::HighlightWidenChanged(widen) => {
                self.theme.model_space.selection_highlight_widen = widen.min(6);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::EffectToggled(enabled) => {
                self.theme.model_space.selection_effect = enabled;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            // SELECTIONPREVIEW is a bitmask and the two checkboxes own one bit
            // each: 1 = rollover while idle, 2 = rollover during a command.
            SelectionMsg::PreviewIdleToggled(enabled) => {
                self.theme.model_space.selection_preview =
                    set_preview_bit(self.theme.model_space.selection_preview, 1, enabled);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::PreviewCommandToggled(enabled) => {
                self.theme.model_space.selection_preview =
                    set_preview_bit(self.theme.model_space.selection_preview, 2, enabled);
                self.persist_settings_if_changed();
                Task::none()
            }

            // "Use Shift to add" is the inverse of PICKADD.
            SelectionMsg::CyclingChanged(on) => {
                self.toggle_selection_cycling(on);
                self.persist_settings_if_changed();
                Task::none()
            }
        }
    }
}
