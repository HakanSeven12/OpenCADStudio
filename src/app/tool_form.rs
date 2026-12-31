//! Windows of built-in commands described as a [`DialogDef`], drawn by the
//! same code as the dialogs of plugins: a command that needs a few fields and
//! a list writes no window of its own.

use super::*;
use ocs_plugin_api::dialog::{DialogDef, DialogEvent, DialogResponse, DialogValue};

pub(in crate::app) type FormValues = std::collections::HashMap<String, DialogValue>;

/// What a built-in form does: on each click or edit, and on its OK.
#[derive(Clone, Copy)]
pub(in crate::app) struct ToolForm {
    pub event: fn(&mut OpenCADStudio, &DialogEvent) -> Task<Message>,
    pub accept: fn(&mut OpenCADStudio, FormValues) -> Task<Message>,
}

impl OpenCADStudio {
    pub(in crate::app) fn open_tool_form(&mut self, def: DialogDef, form: ToolForm) {
        // After it: opening a dialog forgets the form of the one before.
        self.open_plugin_dialog_on_tab(self.active_tab, def, None);
        self.dialogs.tool_form = Some(form);
    }

    /// The form on show, when the open dialog is a built-in one.
    pub(in crate::app) fn tool_form(&self) -> Option<ToolForm> {
        self.dialogs.tool_form.filter(|_| self.dialog_open(ModalKind::PluginDialog))
    }

    pub(in crate::app) fn set_form_values(&mut self, values: impl IntoIterator<Item = (String, DialogValue)>) {
        if let Some(state) = &mut self.plugins.plugin_dialog_state {
            state.update_values(values.into_iter().collect());
        }
    }

    pub(in crate::app) fn tool_form_event(
        &mut self,
        form: ToolForm,
        control_id: String,
        action: String,
        value: Option<DialogValue>,
    ) -> Task<Message> {
        let current_values =
            self.plugins.plugin_dialog_state.as_ref().map(|state| state.collect_response_map()).unwrap_or_default();
        (form.event)(self, &DialogEvent { control_id, action, value, current_values })
    }

    pub(in crate::app) fn accept_tool_form(&mut self, form: ToolForm) -> Task<Message> {
        let response = self.plugins.plugin_dialog_state.as_ref().map(|state| state.collect_response());
        self.close_active_modal();
        match response {
            Some(DialogResponse::Submitted(values)) => (form.accept)(self, values),
            _ => Task::none(),
        }
    }
}

/// Reads the answers of a form.
pub(in crate::app) trait FormRead {
    fn text(&self, id: &str) -> String;
    fn on(&self, id: &str) -> bool;
    fn number(&self, id: &str) -> f64;
    /// The place in the list of the choice made.
    fn index(&self, id: &str) -> usize;
    /// The rows picked in a list.
    fn rows(&self, id: &str) -> Vec<usize>;
}

impl FormRead for FormValues {
    fn text(&self, id: &str) -> String {
        match self.get(id) {
            Some(DialogValue::Text(text) | DialogValue::FilePath(text) | DialogValue::Choice { text, .. }) => text.clone(),
            _ => String::new(),
        }
    }

    fn on(&self, id: &str) -> bool {
        matches!(self.get(id), Some(DialogValue::Bool(true)))
    }

    fn number(&self, id: &str) -> f64 {
        match self.get(id) {
            Some(DialogValue::Number(number)) => *number,
            _ => 0.0,
        }
    }

    fn index(&self, id: &str) -> usize {
        match self.get(id) {
            Some(DialogValue::Choice { index, .. }) => *index,
            _ => 0,
        }
    }

    fn rows(&self, id: &str) -> Vec<usize> {
        match self.get(id) {
            Some(DialogValue::MultiChoice { indices, .. }) => indices.clone(),
            Some(DialogValue::Choice { index, .. }) => vec![*index],
            _ => Vec::new(),
        }
    }
}
