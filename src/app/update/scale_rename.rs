//! How the application handles `ScaleRenameMsg`, the messages of `crate::ui::style::scale_manager`.

use super::*;
use crate::ui::style::scale_manager::ScaleRenameMsg;

impl OpenCADStudio {
    pub(super) fn update_scale_rename(&mut self, msg: ScaleRenameMsg) -> Task<Message> {
        match msg {
            ScaleRenameMsg::Start(name) => {
                // Double-click or Edit...: the card edits this scale.
                self.scale_list.scale_edit_adding = false;
                self.scale_list.scale_edit_error = None;
                self.scale_list.scale_manager_multi = vec![name.clone()];
                self.load_scale_editor(&name);
                self.scale_list.scale_rename_buf = name.clone();
                self.scale_list.scale_rename = Some(name);
                iced::widget::operation::focus(crate::ui::style::scale_manager::rename_input_id())
            }
            ScaleRenameMsg::Edit(s) => {
                self.scale_list.scale_rename_buf = s;
                self.scale_list.scale_edit_error = None;
                Task::none()
            }
            ScaleRenameMsg::Commit => {
                let i = self.active_tab;
                // Refusals as the reference words them: a missing name, a
                // name another scale has, then a ratio that is not positive.
                {
                    let name = self.scale_list.scale_rename_buf.trim().to_string();
                    let old = self.scale_list.scale_rename.clone().unwrap_or_default();
                    let units_open = self.scale_list.scale_edit_adding || !self.scale_units_locked(i, &old);
                    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|v| *v > 0.0);
                    let refusal = if name.is_empty() {
                        Some(
                            crate::t!("No name specified for this scale.  Please enter a name.")
                                .into_owned(),
                        )
                    } else if !name.eq_ignore_ascii_case(&old)
                        && self.tabs[i].scene.session.scale_paper_drawing(&name).is_some()
                    {
                        Some(crate::tf!("{} already exists.", name).into_owned())
                    } else if units_open
                        && (number(&self.scale_list.scale_manager_paper_buf).is_none()
                            || number(&self.scale_list.scale_manager_drawing_buf).is_none())
                    {
                        Some(crate::t!("Invalid scale number.").into_owned())
                    } else {
                        None
                    };
                    if refusal.is_some() {
                        self.scale_list.scale_edit_error = refusal;
                        return Task::none();
                    }
                    self.scale_list.scale_edit_error = None;
                    if !units_open {
                        // Locked units: the stored ratio stays.
                        let selected = self.scale_list.scale_manager_selected.clone();
                        self.load_scale_editor(&selected);
                        self.scale_list.scale_rename_buf = name;
                    }
                }
                if self.scale_list.scale_edit_adding {
                    // Add: a unique name and a positive ratio make the scale.
                    let name = self.scale_list.scale_rename_buf.trim().to_string();
                    let paper = self.scale_list.scale_manager_paper_buf.trim().parse::<f64>().ok();
                    let drawing = self.scale_list.scale_manager_drawing_buf.trim().parse::<f64>().ok();
                    let (Some(paper), Some(drawing)) = (paper, drawing) else {
                        return Task::none();
                    };
                    if name.is_empty()
                        || paper <= 0.0
                        || drawing <= 0.0
                        || self.tabs[i].scene.session.scale_paper_drawing(&name).is_some()
                    {
                        return Task::none();
                    }
                    if self.tabs[i].scene.add_scale(&name, paper, drawing) {
                        self.scale_stage_mark();
                        self.scale_list.scale_edit_adding = false;
                        self.scale_list.scale_rename = None;
                        self.scale_list.scale_manager_multi = vec![name.clone()];
                        self.load_scale_editor(&name);
                    }
                    return Task::none();
                }
                // Edit: the ratio first, then the name.
                self.scale_apply_current();
                if let Some(old) = self.scale_list.scale_rename.take() {
                    let new = self.scale_list.scale_rename_buf.trim().to_string();
                    if !new.is_empty() && !new.eq_ignore_ascii_case(&old) {
                        let (paper, drawing) = self.tabs[i]
                            .scene
                            .session.scale_paper_drawing(&old)
                            .unwrap_or((1.0, 1.0));
                        // Only fall back to add_scale for a built-in fallback (no
                        // real object); never for a real scale whose rename was
                        // rejected (name collision) — that would duplicate it.
                        let ok = self.tabs[i].scene.edit_scale(&old, &new, paper, drawing)
                            || (self.tabs[i].scene.session.scale_paper_drawing(&old).is_none()
                                && self.tabs[i].scene.add_scale(&new, paper, drawing));
                        if ok {
                            if self.tabs[i]
                                .scene
                                .session.document
                                .header
                                .current_annotation_scale
                                .eq_ignore_ascii_case(&old)
                            {
                                self.tabs[i].scene.session.document.header.current_annotation_scale =
                                    new.clone();
                            }
                            if self.scale_list.scale_manager_selected.eq_ignore_ascii_case(&old) {
                                self.load_scale_editor(&new);
                            }
                            self.scale_stage_mark();
                        }
                    }
                }
                Task::none()
            }
        }
    }
}
