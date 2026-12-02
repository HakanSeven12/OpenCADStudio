//! How the application handles `XrefMsg`, the messages of `crate::ui::window::xref_manager`.

use super::*;
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::messages::AttachFileMsg;

impl OpenCADStudio {
    pub(super) fn update_xref(&mut self, msg: XrefMsg) -> Task<Message> {
        let Some(msg) = self.xref_ui.edit(msg) else {
            return Task::none();
        };
        match msg {
            XrefMsg::ManagerRefresh => {
                self.refresh_xref_manager();
                Task::none()
            }
            XrefMsg::ManagerSelect(id) => {
                use crate::ui::window::xref_manager::SelectExtend;
                // Normal GUI list behavior off the globally tracked
                // modifiers (same source as the layer list): plain click
                // selects one row, Ctrl/Cmd toggles, Shift extends a range.
                let extend = if self.keys.ctrl_down {
                    SelectExtend::Toggle
                } else if self.keys.shift_down {
                    SelectExtend::Range
                } else {
                    SelectExtend::Single
                };
                self.xref_ui.xref_manager.click_select(&id, extend);
                self.xref_ui.xref_manager.keys_active = true;
                Task::none()
            }
            XrefMsg::HelpOpen => {
                self.active_modal = Some(super::super::ModalKind::XrefHelp);
                Task::none()
            }
            XrefMsg::PathPick => Task::perform(
                async {
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select New Path").as_ref())
                        .pick_file()
                        .await;
                    match handle {
                        Some(h) => Ok(crate::sys::handle_path(&h)),
                        None => Err("Cancelled".to_string()),
                    }
                },
                |v0| Message::Xref(XrefMsg::PathPickResult(v0)),
            ),
            XrefMsg::PathPickResult(Ok(path)) => {
                // Select New Path applies the picked file to the single
                // direct anchor entry (menu gates the rest).
                let i = self.active_tab;
                let anchor = self.xref_ui.xref_manager.anchor.and_then(|a| {
                    self.xref_ui.xref_manager
                        .entries
                        .get(a)
                        .filter(|_| !self.xref_ui.xref_manager.nested.contains(&a))
                        .map(|e| (e.key, e.name.clone()))
                });
                let Some((key, _)) = anchor else {
                    return Task::none();
                };
                let new_raw = path.to_string_lossy().into_owned();
                self.push_undo_snapshot(i, "XREF-PATH");
                match crate::io::xref::set_ref_path(&mut self.tabs[i].scene.session.document, key, &new_raw)
                {
                    Ok(name) => {
                        self.command_line.push_output(
                            crate::tf!("XREF: Path set for \"{}\" — Reload to apply.", name)
                                .as_ref(),
                        );
                        self.post_ref_op(i);
                    }
                    Err(msg) => self.command_line.push_error(msg.as_str()),
                }
                self.refresh_xref_manager();
                Task::none()
            }
            XrefMsg::PathPickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("XREF: {e}").as_ref());
                }
                Task::none()
            }
            XrefMsg::ManagerReloadAll => {
                #[cfg(target_arch = "wasm32")]
                return self.dispatch_command("XRELOAD");
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.xref_manager_reload_all();
                    Task::none()
                }
            }
            XrefMsg::ManagerOp(op) => {
                self.xref_manager_op(op);
                Task::none()
            }
            XrefMsg::RowOp(id, op) => {
                // Open is not a palette op — it navigates to the file.
                if op == crate::ui::window::xref_manager::XrefPaletteOp::Open {
                    self.xref_ui.xref_manager.right_click_select(&id);
                    self.xref_ui.xref_manager.row_change_path_open = false;
                    if let Some(index) = self.xref_ui.xref_manager.row_index(&id) {
                        if let Some(entry) = self.xref_ui.xref_manager.entries.get(index) {
                            if let Some(found) = entry.found_at.clone() {
                                let is_dwg = found.to_ascii_lowercase().ends_with(".dwg")
                                    || found.to_ascii_lowercase().ends_with(".dxf");
                                self.command_line.push_output(
                                    crate::tf!("XOPEN: opening \"{}\".", found).as_ref(),
                                );
                                if is_dwg {
                                    return self.update(Message::FileOpen(FileOpenMsg::OpenRecent(
                                        std::path::PathBuf::from(found),
                                    )));
                                } else {
                                    #[cfg(not(target_arch = "wasm32"))]
                                    let _ = open::that_detached(&found);
                                }
                            } else {
                                self.command_line.push_error(
                                    crate::t!("File not found — check the saved path.").as_ref(),
                                );
                            }
                        }
                    }
                    return Task::none();
                }
                // Attach prompts the file dialog to pick a drawing to attach.
                if matches!(op, crate::ui::window::xref_manager::XrefPaletteOp::Attach) {
                    self.xref_ui.xref_manager.right_click_select(&id);
                    self.xref_ui.xref_manager.row_change_path_open = false;
                    self.command_line.push_output(crate::t!("XATTACH").as_ref());
                    return self.update(Message::AttachFile(AttachFileMsg::XAttachPick));
                }
                // Row-scoped op: select the row first, then run the op.
                self.xref_ui.xref_manager.right_click_select(&id);
                self.xref_ui.xref_manager.row_change_path_open = false;
                self.xref_manager_op(op);
                Task::none()
            }
            XrefMsg::RowPathPick(id) => {
                self.xref_ui.xref_manager.right_click_select(&id);
                self.xref_ui.xref_manager.row_change_path_open = false;
                self.update(Message::Xref(XrefMsg::PathPick))
            }
            XrefMsg::RowFindReplacePrompt(id) => {
                self.xref_ui.xref_manager.right_click_select(&id);
                self.xref_ui.xref_manager.row_change_path_open = false;
                let prefill = if let Some(index) = self.xref_ui.xref_manager.row_index(&id) {
                    self.xref_ui.xref_manager.entries.get(index).map_or_else(
                        || "XREF Path Find ".to_string(),
                        |entry| {
                            let saved = &entry.saved_path;
                            if let Some(parent) = std::path::Path::new(saved)
                                .parent()
                                .and_then(|p| p.to_str())
                            {
                                if !parent.is_empty() {
                                    format!("XREF Path Find \"{}\" ", parent)
                                } else {
                                    "XREF Path Find ".to_string()
                                }
                            } else {
                                "XREF Path Find ".to_string()
                            }
                        },
                    )
                } else {
                    "XREF Path Find ".to_string()
                };
                self.command_line.input = prefill;
                self.command_line.autocomplete_cursor = None;
                self.command_line.cancel_history_navigation();
                self.command_line.push_info(
                    crate::t!("Specify replacement path: XREF Path Find <old> <new>").as_ref(),
                );
                self.focus_cmd_input()
            }
            XrefMsg::FindReplacePrompt => {
                // No fields in the panel: prefill the command line so the
                // existing `XREF Path Find <old> <new>` parsing runs it.
                self.command_line.input = "XREF Path Find ".to_string();
                self.command_line.autocomplete_cursor = None;
                self.command_line.cancel_history_navigation();
                self.focus_cmd_input()
            }
            XrefMsg::FadeSlide(amount) => {
                let sign = if self.ribbon.xref_fade < 0 { -1 } else { 1 };
                self.ribbon.xref_fade = sign * amount as i32;
                Task::none()
            }
            XrefMsg::FadeCommit => {
                self.set_xref_fade(self.ribbon.xref_fade);
                Task::none()
            }
            // The text goes to Find and Replace, which lists where it occurs.
            XrefMsg::FadeToggle => {
                let fade = self.display_options.xref;
                self.set_xref_fade(if fade == 0 { 50 } else { -fade });
                Task::none()
            }
            // `XrefUi::edit` applied the rest; attaching goes through
            // `update_xref_attach`.
            _ => Task::none(),
        }
    }
}
