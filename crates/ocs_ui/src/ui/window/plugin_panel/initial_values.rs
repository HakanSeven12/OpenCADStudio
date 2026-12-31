//! The values a panel's controls start with.

use std::collections::{HashMap, HashSet};

use ocs_plugin_api::dialog::DialogControl;

/// What each control of a new panel holds, by control id.
#[derive(Default)]
pub(super) struct InitialValues {
    pub(super) text: HashMap<String, String>,
    pub(super) bools: HashMap<String, bool>,
    pub(super) choices: HashMap<String, usize>,
    pub(super) multi_choices: HashMap<String, Vec<usize>>,
    pub(super) colors: HashMap<String, [u8; 3]>,
    pub(super) files: HashMap<String, String>,
    pub(super) tables: HashMap<String, Vec<Vec<String>>>,
    /// The field groups that start folded.
    pub(super) collapsed: HashSet<String>,
}

impl InitialValues {
    /// Adds the value of `c` and of every control in it.
    pub(super) fn add(&mut self, c: &DialogControl) {
        match c {
            DialogControl::Text { id, default, .. }
            | DialogControl::Password { id, default, .. }
            | DialogControl::Date { id, default, .. } => {
                self.text.insert(id.clone(), default.clone());
            }
            DialogControl::Number { id, default, .. }
            | DialogControl::Slider { id, default, .. } => {
                self.text.insert(id.clone(), default.to_string());
            }
            DialogControl::Checkbox { id, default, .. } => {
                self.bools.insert(id.clone(), *default);
            }
            DialogControl::ListRow { id, mark, .. } => {
                if let Some(mark) = mark {
                    self.bools.insert(id.clone(), mark.is_on());
                }
            }
            DialogControl::Choice {
                id, default_index, ..
            }
            | DialogControl::RadioGroup {
                id, default_index, ..
            } => {
                self.choices.insert(id.clone(), *default_index);
            }
            DialogControl::ListBox {
                id,
                default_selected,
                multi_select,
                ..
            } => {
                if *multi_select {
                    self.multi_choices.insert(id.clone(), default_selected.clone());
                } else {
                    self.choices.insert(id.clone(), default_selected.first().copied().unwrap_or(0));
                }
            }
            DialogControl::Color { id, default, .. } => {
                self.colors.insert(id.clone(), *default);
            }
            DialogControl::HostPicker { id, default, .. }
            | DialogControl::TextArea { id, default, .. } => {
                self.text.insert(id.clone(), default.clone());
            }
            DialogControl::CadColorPicker { id, default, .. } => {
                self.text.insert(id.clone(), default.to_string());
            }
            DialogControl::FilePicker {
                id, default_path, ..
            }
            | DialogControl::FolderPicker {
                id, default_path, ..
            } => {
                self.files.insert(id.clone(), default_path.clone());
            }
            DialogControl::Fields {
                id,
                controls,
                collapsed,
                ..
            } => {
                if *collapsed {
                    self.collapsed.insert(id.clone());
                }
                for sub in controls {
                    self.add(sub);
                }
            }
            DialogControl::Table { id, rows, .. } | DialogControl::TypedTable { id, rows, .. } => {
                self.tables.insert(id.clone(), rows.clone());
            }
            DialogControl::Row {
                controls: sub_ctrls,
                ..
            }
            | DialogControl::Column {
                controls: sub_ctrls,
                ..
            }
            | DialogControl::Sized {
                controls: sub_ctrls,
                ..
            }
            | DialogControl::Scroll {
                controls: sub_ctrls,
                ..
            }
            | DialogControl::Tabs {
                pages: sub_ctrls, ..
            }
            | DialogControl::Popup { controls: sub_ctrls, .. } => {
                if let DialogControl::Tabs {
                    id, default_index, ..
                } = c
                {
                    self.choices.insert(id.clone(), *default_index);
                }
                // A popup opens closed.
                if let DialogControl::Popup { id, .. } = c {
                    self.bools.insert(id.clone(), false);
                }
                for sub in sub_ctrls {
                    self.add(sub);
                }
            }
            DialogControl::InfoText { .. } | DialogControl::StyledText { .. } => {}
            DialogControl::Svg { .. } | DialogControl::ImageButton { .. } => {}
            // A host-paged table is display state the host serves; it
            // holds no form value of the plugin's.
            DialogControl::HostPagedTable { .. }
            | DialogControl::Sketch { .. }
            | DialogControl::Map { .. } => {}
            DialogControl::Label { id, text, .. } => {
                self.text.insert(id.clone(), text.clone());
            }
            DialogControl::Button { .. } | DialogControl::StyledButton { .. } => {}
        }
    }
}
