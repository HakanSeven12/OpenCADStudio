//! How the application handles `ParametersMsg`, the messages of `crate::ui::window::parameters_manager`.

use super::*;
use crate::ui::window::parameters_manager::ParametersMsg;

impl OpenCADStudio {
    pub(super) fn update_parameters(&mut self, msg: ParametersMsg) -> Task<Message> {
        match msg {
            ParametersMsg::ManagerEdit(name, cell) => {
                // Whichever order the click's two messages arrive in, the number
                // typed in the cell that was open goes to the parameter it was
                // opened on before this click moves the field somewhere else.
                let _ = self.commit_parameters_manager(false);
                let i = self.active_tab;
                let Some(definition) = self.tabs[i]
                    .active_block_edit_session()
                    .map(|session| session.br_handle)
                else {
                    self.clear_parameters_manager_cell(i);
                    return Task::none();
                };
                let rows = crate::scene::block_parameters_manager::rows(
                    &self.tabs[i].scene.session.document,
                    definition,
                );
                use crate::ui::window::parameters_manager::Cell;
                let Some(row) = rows
                    .iter()
                    .find(|row| row.name.eq_ignore_ascii_case(&name))
                    .filter(|row| match cell {
                        Cell::Description => row.description_writable,
                        Cell::Order => row.order_writable,
                        Cell::Expression | Cell::Value => row.numeric,
                    })
                else {
                    // Nothing to open here, so nothing stays open: a cell left on
                    // another row would take whatever is typed next.
                    self.clear_parameters_manager_cell(i);
                    return Task::none();
                };
                let target = crate::scene::block_parameters_manager::target_of(
                    &self.tabs[i].scene.session.document,
                    definition,
                    &row.name,
                );
                let Some((parameter, Some(component))) = target else {
                    self.clear_parameters_manager_cell(i);
                    return Task::none();
                };
                let name = row.name.clone();
                let opened = match cell {
                    Cell::Description => row.description.clone(),
                    Cell::Order => row.order.clone(),
                    Cell::Expression | Cell::Value => String::new(),
                };
                let panel = &mut self.tabs[i].parameters_panel;
                panel.editing = Some(crate::ui::window::parameters_manager::Edit {
                    definition,
                    parameter,
                    component,
                    name,
                    cell,
                });
                // A text field opens on the text it replaces, as an in-place
                // edit does; a numeric field starts empty so a typed number
                // replaces the printed one without first deleting it.
                panel.edit_buf = opened.clone();
                panel.edit_original = opened;
                iced::widget::operation::focus(
                    crate::ui::window::parameters_manager::edit_input_id(),
                )
            }
            ParametersMsg::ManagerInput(value) => {
                let panel = &mut self.tabs[self.active_tab].parameters_panel;
                if panel.editing.is_some() {
                    panel.edit_buf = value;
                }
                Task::none()
            }
            ParametersMsg::ManagerFilter(value) => {
                self.tabs[self.active_tab].parameters_panel.filter = value;
                Task::none()
            }
            ParametersMsg::ManagerFilterMode(mode) => {
                self.tabs[self.active_tab].parameters_panel.mode = mode;
                self.tabs[self.active_tab].parameters_panel.filter_menu = false;
                Task::none()
            }
            ParametersMsg::ManagerFilterMenu => {
                let panel = &mut self.tabs[self.active_tab].parameters_panel;
                panel.filter_menu = !panel.filter_menu;
                Task::none()
            }
            ParametersMsg::ManagerColumn(column) => {
                let panel = &mut self.tabs[self.active_tab].parameters_panel;
                let index = column.index();
                panel.columns[index] = !panel.columns[index];
                Task::none()
            }
            ParametersMsg::ManagerSearch(value) => {
                self.tabs[self.active_tab].parameters_panel.search = value;
                Task::none()
            }
            ParametersMsg::ManagerCommit => {
                self.commit_parameters_manager(true)
            }
            ParametersMsg::ManagerShow(name) => {
                let _ = self.commit_parameters_manager(false);
                self.toggle_parameters_manager_show(&name)
            }
            ParametersMsg::ManagerFocus(focused) => {
                let commit = {
                    let panel = &self.tabs[self.active_tab].parameters_panel;
                    let Some(edit) = panel.editing.as_ref() else {
                        return Task::none();
                    };
                    let typed = if edit.cell.is_text() {
                        panel.edit_buf != panel.edit_original
                    } else {
                        !panel.edit_buf.trim().is_empty()
                    };
                    typed && focused != Some(crate::ui::window::parameters_manager::edit_input_id())
                };
                if commit {
                    return self.commit_parameters_manager(false);
                }
                Task::none()
            }
        }
    }
}
