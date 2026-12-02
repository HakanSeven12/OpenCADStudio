//! How the application handles `QSelectMsg`, the messages of `crate::app::update::qselect`.

use super::*;
use crate::app::update::qselect::QSelectMsg;

impl OpenCADStudio {
    pub(super) fn update_quick_select(&mut self, msg: QSelectMsg) -> Task<Message> {
        use crate::ui::window::quick_select::{edit, QSelectRefresh};
        let msg = match self.dialogs.qselect.as_mut() {
            Some(state) => match edit(state, msg) {
                Ok(refresh) => {
                    match refresh {
                        QSelectRefresh::Nothing => {}
                        QSelectRefresh::Matches => self.qselect_refresh_live(),
                        QSelectRefresh::ValuesAndMatches => {
                            self.qselect_refresh_values();
                            self.qselect_refresh_live();
                        }
                        QSelectRefresh::TypedValue => self.dialogs.qselect_input_pending = true,
                    }
                    return Task::none();
                }
                Err(msg) => msg,
            },
            None => msg,
        };
        match msg {
            QSelectMsg::Open => self.on_qselect_open(),
            QSelectMsg::Advanced => self.qselect_advanced(),
            QSelectMsg::Close => {
                self.qselect_clear_preview();
                if self.selection_ui.transparent_select.is_some() {
                    if let Some(state) = self.dialogs.qselect.take() {
                        self.dialogs.qselect_settings = Some((&state).into());
                    }
                    self.reset_modal_geometry();
                    return self.finish_transparent_select(None);
                }
                if let Some(state) = self.dialogs.qselect.take() {
                    self.dialogs.qselect_settings = Some((&state).into());
                }
                self.reset_modal_geometry();
                self.return_to_block_dialog(false);
                Task::none()
            }
            QSelectMsg::SetScope(scope) => {
                let i = self.active_tab;
                let available_types = self.tabs[i].scene.qselect_type_counts(scope);
                let type_filter = self.dialogs.qselect.as_ref().and_then(|state| {
                    state
                        .type_filter
                        .as_ref()
                        .filter(|selected| {
                            available_types.iter().any(|(item, _)| item == *selected)
                        })
                        .cloned()
                });
                let available_properties = self.tabs[i]
                    .scene
                    .qselect_properties(type_filter.as_deref(), scope);
                let candidate_count = self.tabs[i].scene.qselect_candidate_count(scope);
                if let Some(state) = self.dialogs.qselect.as_mut() {
                    state.scope = scope;
                    state.available_types = available_types;
                    state.available_properties = available_properties;
                    state.candidate_count = candidate_count;
                    state.type_filter = type_filter;
                    state.property = state.property.as_ref().and_then(|selected| {
                        state
                            .available_properties
                            .iter()
                            .find(|available| available.field == selected.field)
                            .cloned()
                    });
                    state.value.clear();
                    state.error = None;
                    state.normalize_operator();
                }
                self.qselect_refresh_values();
                self.qselect_refresh_live();
                Task::none()
            }
            QSelectMsg::SetType(t) => {
                let i = self.active_tab;
                let scope = self
                    .dialogs.qselect
                    .as_ref()
                    .map_or(crate::app::QSelectScope::CurrentSpace, |state| state.scope);
                let properties = self.tabs[i].scene.qselect_properties(t.as_deref(), scope);
                if let Some(state) = self.dialogs.qselect.as_mut() {
                    let kept_property = state.property.as_ref().and_then(|selected| {
                        properties
                            .iter()
                            .find(|available| available.field == selected.field)
                            .cloned()
                    });
                    state.type_filter = t;
                    state.available_properties = properties;
                    state.property = kept_property;
                    state.value.clear();
                    state.error = None;
                    state.normalize_operator();
                }
                self.qselect_refresh_values();
                self.qselect_refresh_live();
                Task::none()
            }
            QSelectMsg::SampleAdd => {
                self.on_qselect_sample_add();
                Task::none()
            }
            QSelectMsg::PickObject => self.on_qselect_pick_object(),
            QSelectMsg::Window => self.scope_window_pick(true),
            QSelectMsg::EditCondition(index) => {
                let condition = self
                    .dialogs.qselect
                    .as_ref()
                    .and_then(|state| state.conditions.get(index).cloned());
                if let Some(condition) = condition {
                    let scope = self.dialogs.qselect.as_ref().unwrap().scope;
                    let properties = self.tabs[self.active_tab]
                        .scene
                        .qselect_properties(condition.type_filter.as_deref(), scope);
                    if let Some(state) = self.dialogs.qselect.as_mut() {
                        state.available_properties = properties;
                        state.type_filter = condition.type_filter;
                        state.property = condition.property;
                        state.operator = condition.operator;
                        state.value = condition.value;
                        state.editing_condition = Some(index);
                        state.error = None;
                    }
                    self.qselect_refresh_values();
                }
                Task::none()
            }
            QSelectMsg::Apply => {
                let validation_error = self.dialogs.qselect.as_ref().and_then(|state| {
                    let candidate_count = self.tabs[self.active_tab]
                        .scene
                        .qselect_candidate_count(state.scope);
                    state.validation_error(candidate_count)
                });
                if let Some(error) = validation_error {
                    if let Some(state) = self.dialogs.qselect.as_mut() {
                        state.error = Some(error);
                    }
                    return Task::none();
                }
                let i = self.active_tab;
                let to_set = self.dialogs.qselect.as_ref().is_some_and(|state| {
                    state.target == crate::app::QSelectTarget::Set
                        && self.selection_ui.transparent_select.is_none()
                        && !self.block_dialog_waits()
                });
                if to_set {
                    let state = self.dialogs.qselect.as_ref().expect("checked above");
                    if let Some(problem) =
                        self.set_target_problem_in(i, state.target, state.result, &state.set_name)
                    {
                        let text = Self::set_target_problem_text(problem, &state.set_name);
                        if let Some(state) = self.dialogs.qselect.as_mut() {
                            state.error = Some(text);
                        }
                        return Task::none();
                    }
                }
                let Some(state) = self.dialogs.qselect.take() else {
                    return Task::none();
                };
                self.dialogs.qselect_settings = Some((&state).into());
                self.reset_modal_geometry();
                let conditions = if state.conditions.is_empty() {
                    vec![state.draft_condition()]
                } else {
                    state.conditions.clone()
                };
                let matches = self.qselect_cached_matches(state.scope, conditions, state.mode);
                self.qselect_clear_preview();
                if to_set {
                    return self.send_matches_to_set(state.result, &state.set_name, &matches);
                }
                let matched = self.tabs[i].scene.apply_found(std::sync::Arc::unwrap_or_clone(matches), state.result);
                if self.selection_ui.transparent_select.is_some() {
                    return self.finish_transparent_select(Some(matched));
                }
                self.command_line
                    .push_output(crate::tf!("QSELECT: {} object(s) selected.", matched).as_ref());
                self.refresh_properties();
                if self.return_to_block_dialog(true) {
                    return Task::none();
                }
                // FILTER may be opened from a still-focused command input.
                // Release text focus so Delete and clipboard shortcuts act
                // on the resulting pick-first selection, not on that input.
                self.unfocus_widgets()
            }
            // `quick_select::edit` applied the rest, or no dialog is open.
            _ => Task::none(),
        }
    }
}
