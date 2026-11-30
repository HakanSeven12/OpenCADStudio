//! How the application handles `NamedParametersMsg`, the messages of `crate::ui::window::named_parameters`.

use super::*;
use crate::ui::window::named_parameters::NamedParametersMsg;

impl OpenCADStudio {
    pub(super) fn update_named_parameters(&mut self, msg: NamedParametersMsg) -> Task<Message> {
        match msg {
            NamedParametersMsg::Open => {
                let i = self.active_tab;
                self.named_parameter_editor_rows = self.tabs[i]
                    .scene
                    .named_parameters()
                    .iter()
                    .map(|p| crate::ui::window::named_parameters::ParamEditorRow {
                        name: p.name.clone(),
                        formula: p.source.clone(),
                    })
                    .collect();
                self.active_modal = Some(super::super::ModalKind::NamedParameters);
                Task::none()
            }
            NamedParametersMsg::Input { idx, field, value } => {
                use crate::ui::window::named_parameters::ParamField;
                if let Some(row) = self.named_parameter_editor_rows.get_mut(idx) {
                    match field {
                        ParamField::Name => row.name = value,
                        ParamField::Formula => row.formula = value,
                    }
                }
                Task::none()
            }
            NamedParametersMsg::Add => {
                self.named_parameter_editor_rows
                    .push(crate::ui::window::named_parameters::ParamEditorRow::default());
                Task::none()
            }
            NamedParametersMsg::Remove(idx) => {
                if idx < self.named_parameter_editor_rows.len() {
                    self.named_parameter_editor_rows.remove(idx);
                }
                Task::none()
            }
            NamedParametersMsg::Apply => {
                self.apply_named_parameter_editor_rows();
                Task::none()
            }
        }
    }
}
