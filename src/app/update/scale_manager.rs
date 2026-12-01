//! How the application handles `ScaleManagerMsg`, the messages of `crate::ui::style::scale_manager`.

use super::*;
use crate::ui::style::scale_manager::ScaleManagerMsg;
use crate::ui::style::scale_manager::ScaleRenameMsg;

impl OpenCADStudio {
    pub(super) fn update_scale_manager(&mut self, msg: ScaleManagerMsg) -> Task<Message> {
        match msg {
            ScaleManagerMsg::Open => {
                let i = self.active_tab;
                self.scale_list.scale_popup_open = false;
                // Snapshot so New / Copy / Delete / edits revert if closed
                // without Apply.
                self.scale_stage_begin();
                self.scale_list.scale_reset_asking = false;
                self.scale_list.scale_delete_asking = false;
                self.scale_list.scale_edit_adding = false;
                // Fallback scales are virtual (no real objects), so they can't
                // be edited or renamed. Materialise the standard set into real
                // staged objects so the manager behaves like a drawing with its
                // own list; the stage reverts them on close unless applied.
                if self.tabs[i].scene.ensure_real_scale_list() {
                    self.scale_stage_materialized();
                }
                self.scale_list.scale_rename = None;
                let cur = self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_annotation_scale
                    .clone();
                // Select the current scale, or the first one if it isn't listed.
                if self.tabs[i].scene.session.scale_paper_drawing(&cur).is_some() {
                    self.load_scale_editor(&cur);
                } else if let Some((first, _, _)) =
                    self.tabs[i].scene.scale_list().into_iter().next()
                {
                    self.load_scale_editor(&first);
                }
                self.scale_list.scale_manager_multi = vec![self.scale_list.scale_manager_selected.clone()];
                self.active_modal = Some(crate::app::ModalKind::ScaleManager);
                Task::none()
            }
            ScaleManagerMsg::Select(name) => {
                // Ctrl toggles a row, Shift picks the run from the last
                // clicked row, a plain click picks the row alone.
                let i = self.active_tab;
                let order = self.tabs[i].scene.scale_names_in_list_order();
                let at = |n: &str| order.iter().position(|o| o.eq_ignore_ascii_case(n));
                let anchor = self.scale_list.scale_manager_selected.clone();
                if self.keys.shift_down && !anchor.is_empty() {
                    if let (Some(a), Some(b)) = (at(&anchor), at(&name)) {
                        let (a, b) = if a <= b { (a, b) } else { (b, a) };
                        self.scale_list.scale_manager_multi = order[a..=b].to_vec();
                    }
                    return Task::none();
                }
                if self.keys.ctrl_down {
                    if let Some(pos) = self
                        .scale_list.scale_manager_multi
                        .iter()
                        .position(|s| s.eq_ignore_ascii_case(&name))
                    {
                        self.scale_list.scale_manager_multi.remove(pos);
                        // Edit and Move act on the selected row: the last
                        // one still picked, not the one just dropped.
                        if let Some(last) = self.scale_list.scale_manager_multi.last().cloned() {
                            self.load_scale_editor(&last);
                        }
                        return Task::none();
                    }
                    self.scale_list.scale_manager_multi.push(name.clone());
                } else {
                    self.scale_list.scale_manager_multi = vec![name.clone()];
                }
                self.load_scale_editor(&name);
                Task::none()
            }
            ScaleManagerMsg::PaperBuf(s) => {
                if self.scale_card_units_locked() {
                    return Task::none();
                }
                self.scale_list.scale_manager_paper_buf = s;
                self.scale_list.scale_edit_error = None;
                Task::none()
            }
            ScaleManagerMsg::DrawingBuf(s) => {
                if self.scale_card_units_locked() {
                    return Task::none();
                }
                self.scale_list.scale_manager_drawing_buf = s;
                self.scale_list.scale_edit_error = None;
                Task::none()
            }
            ScaleManagerMsg::New => {
                // Add opens the card with a fresh name and 1 : 1; the scale
                // joins the list's end only when the card is applied.
                // The name starts empty as the reference's Add Scale does.
                self.scale_list.scale_edit_adding = true;
                self.scale_list.scale_edit_error = None;
                self.scale_list.scale_rename_buf = String::new();
                self.scale_list.scale_rename = Some(String::new());
                self.scale_list.scale_manager_paper_buf = "1".into();
                self.scale_list.scale_manager_drawing_buf = "1".into();
                iced::widget::operation::focus(crate::ui::style::scale_manager::rename_input_id())
            }
            ScaleManagerMsg::Edit => {
                let name = self.scale_list.scale_manager_selected.clone();
                if name.is_empty() || self.scale_list.scale_manager_multi.len() > 1 {
                    return Task::none();
                }
                self.update(Message::ScaleRename(ScaleRenameMsg::Start(name)))
            }
            ScaleManagerMsg::EditCancel => {
                self.scale_list.scale_rename = None;
                self.scale_list.scale_edit_error = None;
                self.scale_list.scale_edit_adding = false;
                let selected = self.scale_list.scale_manager_selected.clone();
                self.load_scale_editor(&selected);
                Task::none()
            }
            ScaleManagerMsg::Copy => {
                // Duplicate the selected scale under a unique name (staged).
                self.scale_apply_current();
                let i = self.active_tab;
                let sel = self.scale_list.scale_manager_selected.clone();
                if !sel.is_empty() {
                    let (paper, drawing) = self.tabs[i]
                        .scene
                        .session.scale_paper_drawing(&sel)
                        .unwrap_or((1.0, 1.0));
                    let name = self.unique_scale_name(&sel);
                    if self.tabs[i].scene.add_scale(&name, paper, drawing) {
                        self.load_scale_editor(&name);
                        self.scale_stage_mark();
                    }
                }
                Task::none()
            }
            ScaleManagerMsg::Move(step) => {
                if self.scale_list.scale_manager_multi.len() > 1 {
                    return Task::none();
                }
                let i = self.active_tab;
                let selected = self.scale_list.scale_manager_selected.clone();
                if self.tabs[i].scene.move_scale(&selected, step) {
                    self.scale_stage_mark();
                }
                Task::none()
            }
            ScaleManagerMsg::Reset => {
                self.scale_list.scale_reset_asking = true;
                Task::none()
            }
            ScaleManagerMsg::ResetChoice(choice) => {
                self.scale_list.scale_reset_asking = false;
                if choice < 3 {
                    // Reset takes effect at once, as the reference's does:
                    // the scales in use stay, the rest go, the chosen default
                    // list is added after them.
                    let i = self.active_tab;
                    let keep: Vec<String> = self.tabs[i]
                        .scene
                        .scale_names_in_list_order()
                        .into_iter()
                        .filter(|name| self.anno_scale_referenced(i, name))
                        .collect();
                    self.tabs[i]
                        .scene
                        .reset_scale_list_to(&keep, choice != 1, choice != 0);
                    self.scale_stage_mark();
                    self.scale_stage_commit();
                    let first = self.tabs[i]
                        .scene
                        .scale_names_in_list_order()
                        .into_iter()
                        .next();
                    if let Some(first) = first {
                        self.scale_list.scale_manager_multi = vec![first.clone()];
                        self.load_scale_editor(&first);
                    }
                }
                Task::none()
            }
            ScaleManagerMsg::Ok => {
                self.scale_stage_commit();
                self.close_active_modal();
                Task::none()
            }
            ScaleManagerMsg::Apply => {
                // Fold the editor into the selected scale, then commit the staged
                // transaction (this edit plus any New / Copy / Delete since open)
                // as one undo entry.
                self.scale_apply_current();
                self.scale_stage_commit();
                Task::none()
            }
            ScaleManagerMsg::Delete => {
                // Staged: reverted on close unless OK commits it. A scale in
                // use is never deleted; with some in use among the picked
                // ones the window asks before dropping the rest.
                let i = self.active_tab;
                let picked = self.scale_list.scale_manager_multi.clone();
                let used = picked
                    .iter()
                    .filter(|name| self.anno_scale_referenced(i, name))
                    .count();
                if picked.is_empty() || used == picked.len() {
                    return Task::none();
                }
                if used > 0 {
                    self.scale_list.scale_delete_asking = true;
                    return Task::none();
                }
                self.update(Message::ScaleManager(ScaleManagerMsg::DeleteChoice(true)))
            }
            ScaleManagerMsg::DeleteChoice(delete) => {
                self.scale_list.scale_delete_asking = false;
                if delete {
                    let i = self.active_tab;
                    let picked = std::mem::take(&mut self.scale_list.scale_manager_multi);
                    let unused: Vec<String> = picked
                        .into_iter()
                        .filter(|name| !self.anno_scale_referenced(i, name))
                        .collect();
                    let mut removed = false;
                    for name in &unused {
                        removed |= self.tabs[i].scene.remove_scale(name);
                    }
                    if removed {
                        self.scale_list.scale_manager_selected.clear();
                        self.scale_list.scale_manager_paper_buf.clear();
                        self.scale_list.scale_manager_drawing_buf.clear();
                        self.scale_stage_mark();
                    }
                }
                Task::none()
            }
            ScaleManagerMsg::SetCurrent => {
                // Set Current takes effect immediately, exactly like the scale
                // pill — it isn't part of the staged list transaction, so it is
                // never rolled back when the manager closes.
                let i = self.active_tab;
                let sel = self.scale_list.scale_manager_selected.clone();
                let previous = self.tabs[i].scene.displayed_annotation_scale_handle();
                if let Some(scale) = self.tabs[i].scene.set_annotation_scale_named(&sel) {
                    if self.anno_scale.annotation_auto_scale > 0 {
                        self.tabs[i].scene.add_annotation_scale_to_objects(
                            scale,
                            previous,
                            self.anno_scale.annotation_auto_scale as u8,
                        );
                    }
                    self.tabs[i].dirty = true;
                }
                Task::none()
            }
        }
    }
}
