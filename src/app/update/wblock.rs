//! How the application handles `WblockMsg`, the messages of `crate::ui::window::wblock`.

use super::*;
use crate::ui::window::wblock::WblockMsg;

impl OpenCADStudio {
    pub(super) fn update_wblock(&mut self, msg: WblockMsg) -> Task<Message> {
        match msg {
            WblockMsg::Save(block_name) => {
                if self.lifecycle.read_only {
                    self.command_line.push_error(
                        crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
                    );
                    return Task::none();
                }
                let name = block_name.clone();
                let title = if block_name == "-" {
                    crate::t!("Create Drawing File").into_owned()
                } else {
                    crate::t!("Save Block As").into_owned()
                };
                Task::perform(
                    async move {
                        let path = crate::sys::file_dialog()
                            .set_title(&title)
                            .set_file_name("block.dwg")
                            .add_filter(crate::t!("DWG Files").as_ref(), &["dwg"])
                            .add_filter(crate::t!("DXF Files").as_ref(), &["dxf"])
                            .save_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h));
                        (name, path)
                    },
                    |(name, path)| Message::Wblock(WblockMsg::SaveResult(name, path)),
                )
            }
            WblockMsg::SaveResult(block_name, Some(path)) if block_name == "-" => {
                self.dispatch_command(&format!("_-WBLOCKFILE {}", path.display()))
            }
            WblockMsg::SaveResult(block_name, Some(path)) => {
                self.on_wblock_save_result_some(block_name, path)
            }
            WblockMsg::SaveResult(_, None) => Task::none(),
            WblockMsg::WriteFinished(block_name, path, result) => {
                // A written file is not reported (as in the reference); a
                // failed write is.
                let _ = (&block_name, &path);
                if let Err(error) = result {
                    self.command_line
                        .push_error(crate::tf!("WBLOCK save failed: {error}").as_ref());
                }
                Task::none()
            }
            WblockMsg::SourceMode(mode) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.source_mode = mode;
                }
                Task::none()
            }
            WblockMsg::BlockName(name) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.block_name = name;
                }
                Task::none()
            }
            WblockMsg::BlockSelect(name) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.block_name = name.clone();
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        let current_path = std::path::Path::new(&state.file_path);
                        let file_stem = current_path.file_stem().and_then(|s| s.to_str());
                        let is_default_or_block = file_stem == Some("new_block")
                            || state
                                .existing_blocks
                                .iter()
                                .any(|b| Some(b.as_str()) == file_stem);
                        if is_default_or_block {
                            let new_file_name = format!("{}.dwg", trimmed);
                            if let Some(parent) = current_path.parent() {
                                if !parent.as_os_str().is_empty() {
                                    state.file_path =
                                        parent.join(new_file_name).to_string_lossy().to_string();
                                } else {
                                    state.file_path = new_file_name;
                                }
                            } else {
                                state.file_path = new_file_name;
                            }
                        }
                    }
                }
                Task::none()
            }
            WblockMsg::PickPoint => {
                self.active_modal = None;
                let cmd = crate::modules::insert::wblock::WblockPickBasePointCommand;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[self.active_tab].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            WblockMsg::BaseX(val) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.base_point_x = val;
                }
                Task::none()
            }
            WblockMsg::BaseY(val) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.base_point_y = val;
                }
                Task::none()
            }
            WblockMsg::BaseZ(val) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.base_point_z = val;
                }
                Task::none()
            }
            WblockMsg::SelectObjects => {
                self.active_modal = None;
                use crate::modules::draw::select::SelectObjectsCommand;
                let cmd = SelectObjectsCommand::plain("WBLOCK", "WBLOCK_OBJECTS_GATHERED");
                self.command_line.push_info(&cmd.prompt());
                self.tabs[self.active_tab].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            WblockMsg::QuickSelect => {
                self.active_modal = None;
                self.on_qselect_open()
            }
            WblockMsg::ObjectMode(mode) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.object_mode = mode;
                }
                Task::none()
            }
            WblockMsg::FilePath(path) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.file_path = path;
                }
                Task::none()
            }
            WblockMsg::BrowsePath => {
                let default_name = if let Some(state) = self.dialogs.wblock.as_ref() {
                    let p = std::path::Path::new(&state.file_path);
                    p.file_name()
                        .and_then(|f| f.to_str())
                        .unwrap_or("new_block.dwg")
                        .to_string()
                } else {
                    "new_block.dwg".to_string()
                };
                Task::perform(
                    async move {
                        let path = crate::sys::file_dialog()
                            .set_title(crate::t!("Save Block As").as_ref())
                            .set_file_name(&default_name)
                            .add_filter(crate::t!("DWG Files").as_ref(), &["dwg"])
                            .add_filter(crate::t!("DXF Files").as_ref(), &["dxf"])
                            .save_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h));
                        path
                    },
                    |v0| Message::Wblock(WblockMsg::BrowsePathResult(v0)),
                )
            }
            WblockMsg::BrowsePathResult(opt_path) => {
                if let Some(path) = opt_path {
                    if let Some(state) = self.dialogs.wblock.as_mut() {
                        state.file_path = path.to_string_lossy().to_string();
                    }
                }
                Task::none()
            }
            WblockMsg::Unit(unit) => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.unit = unit;
                }
                Task::none()
            }
            WblockMsg::DismissError => {
                if let Some(state) = self.dialogs.wblock.as_mut() {
                    state.error_message = None;
                }
                Task::none()
            }
            WblockMsg::Help => {
                self.command_line.push_info(
                    crate::t!("WBLOCK writes objects, a block, or the entire drawing to a new drawing file.").as_ref(),
                );
                Task::none()
            }
            WblockMsg::Apply => {
                if self.lifecycle.read_only {
                    self.dialogs.wblock = None;
                    self.active_modal = None;
                    self.command_line.push_error(
                        crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
                    );
                    return Task::none();
                }
                let Some(state) = self.dialogs.wblock.as_mut() else {
                    return Task::none();
                };
                use crate::ui::window::wblock::{WblockObjectMode, WblockSourceMode};
                match state.source_mode {
                    WblockSourceMode::Block => {
                        let name = state.block_name.trim();
                        if name.is_empty() {
                            state.error_message = Some(
                                crate::t!("Please select or enter a block name.").into_owned(),
                            );
                            return Task::none();
                        }
                        let i = self.active_tab;
                        if self.tabs[i]
                            .scene
                            .session.document
                            .block_records
                            .get(name)
                            .is_none()
                        {
                            state.error_message = Some(
                                crate::tf!("Block \"{}\" does not exist in drawing.", name)
                                    .into_owned(),
                            );
                            return Task::none();
                        }
                    }
                    WblockSourceMode::Objects => {
                        if state.selected_handles.is_empty() {
                            state.error_message = Some(
                                crate::t!("No objects selected. You must select objects to define a block.")
                                    .into_owned(),
                            );
                            return Task::none();
                        }
                    }
                    WblockSourceMode::EntireDrawing => {}
                }

                let path_str = state.file_path.trim().to_string();
                if path_str.is_empty() {
                    state.error_message =
                        Some(crate::t!("Please specify a file name and path.").into_owned());
                    return Task::none();
                }

                let mut path = std::path::PathBuf::from(path_str);
                if path.extension().is_none() {
                    path.set_extension("dwg");
                }

                let i = self.active_tab;
                if let Some(current_path) = self.tabs[i].current_path.as_ref() {
                    if current_path == &path {
                        state.error_message = Some(
                            crate::t!("Cannot write to the current drawing file.").into_owned(),
                        );
                        return Task::none();
                    }
                }

                let state = self.dialogs.wblock.take().unwrap();
                self.active_modal = None;
                use crate::modules::insert::block_cmdline::WblockSource;
                use crate::ui::window::block_definition::BlockObjectMode;
                let mode = match state.object_mode {
                    WblockObjectMode::Retain => BlockObjectMode::Retain,
                    WblockObjectMode::Convert => BlockObjectMode::Convert,
                    WblockObjectMode::Delete => BlockObjectMode::Delete,
                };
                crate::modules::insert::block_cmdline::defaults().wblock_mode = mode;
                self.absorb_command_settings();
                self.persist_settings_if_changed();
                let source = match state.source_mode {
                    WblockSourceMode::Block => {
                        WblockSource::Block(state.block_name.trim().to_string())
                    }
                    WblockSourceMode::EntireDrawing => WblockSource::Drawing,
                    WblockSourceMode::Objects => WblockSource::Objects {
                        handles: state.selected_handles.clone(),
                        base: state.parse_base_point(),
                        mode,
                    },
                };
                self.wblock_write(i, source, path, state.unit)
            }
        }
    }
}
