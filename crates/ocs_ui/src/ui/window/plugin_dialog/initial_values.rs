//! The values a dialog's controls start with.

use super::*;

/// What each control of a new dialog holds, by control id.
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
    /// Adds the value of `control` and of every control in it.
    pub(super) fn add(&mut self, control: &DialogControl) {
        match control {
            DialogControl::InfoText { .. }
            | DialogControl::StyledText { .. }
            | DialogControl::Svg { .. }
            | DialogControl::ImageButton { .. }
            | DialogControl::HostPagedTable { .. }
            | DialogControl::Map { .. }
            | DialogControl::Sketch { .. } => {}
            DialogControl::Label { id, text, .. } => {
                self.text.insert(id.clone(), text.clone());
            }
            DialogControl::Button { .. } | DialogControl::StyledButton { .. } => {}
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
                    let first = default_selected.first().copied().unwrap_or(0);
                    self.choices.insert(id.clone(), first);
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
            DialogControl::Table { id, rows, .. } | DialogControl::TypedTable { id, rows, .. } => {
                self.tables.insert(id.clone(), rows.clone());
            }
            // A tab strip's selection reads its `default_index` until a
            // tab is picked, like a choice the user has not touched.
            DialogControl::Row { controls, .. }
            | DialogControl::Column { controls, .. }
            | DialogControl::Sized { controls, .. }
            | DialogControl::Scroll { controls, .. }
            | DialogControl::Tabs {
                pages: controls, ..
            }
            | DialogControl::Popup { controls, .. } => {
                for c in controls {
                    self.add(c);
                }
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
                for c in controls {
                    self.add(c);
                }
            }
        }
    }
}
