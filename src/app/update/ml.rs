//! How the application handles `MlMsg`, the messages of `crate::ui::style::mlstyle`.

use super::*;
use crate::ui::style::mlstyle::MlMsg;

impl OpenCADStudio {
    pub(super) fn update_ml(&mut self, msg: MlMsg) -> Task<Message> {
        match msg {
            MlMsg::StyleDialogOpen => self.on_ml_style_dialog_open(),
            MlMsg::StyleDialogClose => {
                self.close_active_modal();
                Task::none()
            }
            MlMsg::StyleDialogSelect(name) => {
                self.stage_mlstyle_bufs();
                self.style_dialogs.mlstyle_selected = name;
                let i = self.active_tab;
                self.load_mlstyle_bufs(i);
                Task::none()
            }
            MlMsg::StyleDialogTab(tab) => {
                self.style_dialogs.mlstyle_tab = tab;
                Task::none()
            }
            MlMsg::StyleDialogCompare(name) => {
                self.style_dialogs.mlstyle_compare = name;
                Task::none()
            }
            MlMsg::StyleDialogSetCurrent => {
                use document::objects::ObjectType;
                let i = self.active_tab;
                let name = self.style_dialogs.mlstyle_selected.clone();
                let exists = self.tabs[i]
                    .scene
                    .session.document
                    .objects
                    .values()
                    .any(|o| matches!(o, ObjectType::MLineStyle(s) if s.name == name));
                if exists {
                    // Staged: persists on Apply.
                    self.tabs[i].scene.session.document.header.multiline_style = name.clone();
                    self.command_line
                        .push_output(crate::tf!("Current multiline style: {}", name).as_ref());
                }
                Task::none()
            }
            MlMsg::StyleApply => {
                self.stage_mlstyle_bufs();
                self.style_stage_commit();
                Task::none()
            }
            MlMsg::StyleDialogNew => self.style_new(crate::app::StyleKind::MLine),
            MlMsg::StyleDialogCopy => self.style_copy(crate::app::StyleKind::MLine),
            MlMsg::StyleDialogDelete => {
                self.style_delete(crate::app::StyleKind::MLine);
                Task::none()
            }
            MlMsg::StyleEdit { field, value } => {
                match field {
                    "description" => self.mline_style_dialog.mln_description = value,
                    "start_angle" => self.mline_style_dialog.mln_start_angle = value,
                    "end_angle" => self.mline_style_dialog.mln_end_angle = value,
                    "fill_color" => self.mline_style_dialog.mln_fill_color = value,
                    _ => {}
                }
                self.stage_mlstyle_bufs();
                Task::none()
            }
            MlMsg::StyleToggle(field) => {
                let i = self.active_tab;
                if let Some(style) = self.mlstyle_mut(i) {
                    match field {
                        "fill" => style.flags.fill_on = !style.flags.fill_on,
                        "joints" => style.flags.display_joints = !style.flags.display_joints,
                        "start_square" => {
                            style.flags.start_square_cap = !style.flags.start_square_cap
                        }
                        "start_inner" => {
                            style.flags.start_inner_arcs_cap = !style.flags.start_inner_arcs_cap
                        }
                        "start_round" => style.flags.start_round_cap = !style.flags.start_round_cap,
                        "end_square" => style.flags.end_square_cap = !style.flags.end_square_cap,
                        "end_inner" => {
                            style.flags.end_inner_arcs_cap = !style.flags.end_inner_arcs_cap
                        }
                        "end_round" => style.flags.end_round_cap = !style.flags.end_round_cap,
                        _ => {}
                    }
                }
                Task::none()
            }
            MlMsg::StyleElementEdit {
                index,
                field,
                value,
            } => {
                if let Some(element) = self.mline_style_dialog.mln_elements.get_mut(index) {
                    match field {
                        "offset" => element[0] = value,
                        "color" => element[1] = value,
                        "linetype" => element[2] = value,
                        _ => {}
                    }
                }
                self.stage_mlstyle_bufs();
                Task::none()
            }
            MlMsg::StyleElementAdd => {
                let i = self.active_tab;
                if let Some(style) = self.mlstyle_mut(i) {
                    style
                        .elements
                        .push(document::objects::MLineStyleElement::default());
                }
                self.load_mlstyle_bufs(i);
                Task::none()
            }
            MlMsg::StyleElementDelete(index) => {
                let i = self.active_tab;
                if let Some(style) = self.mlstyle_mut(i) {
                    if style.elements.len() > 1 && index < style.elements.len() {
                        style.elements.remove(index);
                    }
                }
                self.load_mlstyle_bufs(i);
                Task::none()
            }
        }
    }
}
