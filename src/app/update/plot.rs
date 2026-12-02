//! How the application handles `PlotMsg`, the messages of `crate::ui::window::plot`.

use super::*;
use crate::ui::window::plot::PlotMsg;

impl OpenCADStudio {
    pub(super) fn update_plot(&mut self, msg: PlotMsg) -> Task<Message> {
        match msg {
            PlotMsg::DialogOpen => self.on_plot_dialog_open(),
            PlotMsg::Dlg(m) => self.on_plot_dlg(m),
            // ── Plot / Export ─────────────────────────────────────────────
            export @ (PlotMsg::Export | PlotMsg::ExportDwf) => {
                let dwf = matches!(export, PlotMsg::ExportDwf);
                #[cfg(target_arch = "wasm32")]
                if dwf {
                    self.command_line.push_error(
                        crate::t!("DWF export is not available in the web version.").as_ref(),
                    );
                    return Task::none();
                }
                let (stem, preset) = self.plot_output_target();
                if let Some(path) = preset {
                    let path = if dwf {
                        path.with_extension("dwf")
                    } else {
                        path
                    };
                    return Task::done(Message::Plot(PlotMsg::ExportPath(Some(path))));
                }
                // The save dialog follows the dialog's file device, so the
                // SVG choice proposes `stem.svg` up front; EXPORTDWF
                // proposes `stem.dwf`.
                #[cfg(not(target_arch = "wasm32"))]
                let svg = if self.plot_ui.plot_dialog.file_image && !dwf {
                    crate::output::pdf_export::PlotFileKind::Image
                } else if dwf || self.plot_ui.plot_dialog.file_dwf {
                    crate::output::pdf_export::PlotFileKind::Dwf
                } else if self.plot_ui.plot_dialog.file_svg {
                    crate::output::pdf_export::PlotFileKind::Svg
                } else {
                    crate::output::pdf_export::PlotFileKind::Pdf
                };
                #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
                {
                    let Some(window_id) = self.windows.main_window else {
                        return Task::done(Message::Plot(PlotMsg::ExportPath(None)));
                    };
                    iced::window::run(window_id, move |parent| {
                        crate::output::pdf_export::pick_plot_path_owned(stem, parent, svg)
                    })
                    .map(|v0| Message::Plot(PlotMsg::ExportPath(v0)))
                }
                #[cfg(target_os = "windows")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_async(stem, svg),
                        |v0| Message::Plot(PlotMsg::ExportPath(v0)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_owned(stem),
                        |v0| Message::Plot(PlotMsg::ExportPath(v0)),
                    )
                }
            }
            PlotMsg::ExportPath(None) => Task::none(),
            PlotMsg::ExportPath(Some(path)) => self.on_plot_export_path_some(path),
            PlotMsg::WindowExport => {
                let (stem, preset) = self.plot_output_target();
                if let Some(path) = preset {
                    return Task::done(Message::Plot(PlotMsg::WindowExportPath(Some(path))));
                }
                #[cfg(not(target_arch = "wasm32"))]
                let svg = if self.plot_ui.plot_dialog.file_image {
                    crate::output::pdf_export::PlotFileKind::Image
                } else if self.plot_ui.plot_dialog.file_dwf {
                    crate::output::pdf_export::PlotFileKind::Dwf
                } else if self.plot_ui.plot_dialog.file_svg {
                    crate::output::pdf_export::PlotFileKind::Svg
                } else {
                    crate::output::pdf_export::PlotFileKind::Pdf
                };
                #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
                {
                    let Some(window_id) = self.windows.main_window else {
                        return Task::done(Message::Plot(PlotMsg::WindowExportPath(None)));
                    };
                    iced::window::run(window_id, move |parent| {
                        crate::output::pdf_export::pick_plot_path_owned(stem, parent, svg)
                    })
                    .map(|v0| Message::Plot(PlotMsg::WindowExportPath(v0)))
                }
                #[cfg(target_os = "windows")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_async(stem, svg),
                        |v0| Message::Plot(PlotMsg::WindowExportPath(v0)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_owned(stem),
                        |v0| Message::Plot(PlotMsg::WindowExportPath(v0)),
                    )
                }
            }
            PlotMsg::WindowExportPath(None) => Task::none(),
            PlotMsg::WindowExportPath(Some(path)) => {
                self.on_plot_window_export_path_some(path)
            }
            // ── Plot Style Table ──────────────────────────────────────────────
            PlotMsg::StyleLoad => {
                let tab = &self.tabs[self.active_tab];
                let id = tab.id;
                let layout = tab.scene.session.current_layout.clone();
                Task::perform(crate::io::pick_plot_style(), move |result| {
                    Message::Plot(PlotMsg::StyleLoaded(id, layout.clone(), result))
                })
            }
            PlotMsg::StyleLoaded(id, layout, Ok(Some(picked))) => {
                let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
                    return Task::none();
                };
                if let Err(error) = self.bind_picked_plot_style(i, &layout, &picked) {
                    self.command_line.push_error(&error);
                    return Task::none();
                }
                if i != self.active_tab || self.tabs[i].scene.session.current_layout != layout {
                    return Task::none();
                }
                let table = picked.table;
                self.plot_ui.plot_dialog.style_name = table.name.clone();
                self.plot_ui.plot_dialog.apply_plot_styles = true;
                self.plot_ui.plot_dialog.style_missing = false;
                self.plot_ui.plot_dialog.style_error = None;
                self.report_plot_style_warnings(&table);
                self.command_line.push_output(
                    crate::tf!(
                        "Plot style '{}' loaded ({} color entries).",
                        table.name,
                        table
                            .aci_entries
                            .iter()
                            .filter(|e| e.color.is_some())
                            .count()
                    )
                    .as_ref(),
                );
                self.plot_style_panel.active_plot_style = Some(table);
                if self.dialog_open(super::super::ModalKind::Plotstyle) {
                    self.plot_style_panel.plotstyle_panel_baseline = Some(self.plot_style_panel.active_plot_style.clone());
                }
                self.plot_ui.plot_dialog.plot_styles = crate::io::plot_style::available_table_names();
                Task::none()
            }
            PlotMsg::StyleLoaded(_, _, Ok(None)) => Task::none(),
            PlotMsg::StyleLoaded(id, layout, Err(error)) => {
                // The file the user pointed at could not be read: say why,
                // in the dialog as well as on the command line.
                self.command_line.push_error(&error);
                let tab = &self.tabs[self.active_tab];
                if tab.id == id && tab.scene.session.current_layout == layout {
                    self.plot_ui.plot_dialog.style_error = Some(error);
                }
                Task::none()
            }
            PlotMsg::StyleClear => {
                self.plot_style_panel.active_plot_style = None;
                self.plot_ui.plot_dialog.style_name.clear();
                self.plot_ui.plot_dialog.style_missing = false;
                self.commit_plotstyle_panel_baseline();
                self.command_line
                    .push_output(crate::t!("Plot style table cleared.").as_ref());
                Task::none()
            }
            // ── Plot Style Panel ──────────────────────────────────────────────
            PlotMsg::StylePanelOpen => {
                // The Plot dialog's selected table is authoritative. Make sure
                // the editor opens that table rather than a stale active table.
                let selected_style = self.plot_ui.plot_dialog.style_name.clone();

                if selected_style.is_empty() {
                    self.plot_style_panel.active_plot_style = None;
                } else {
                    let needs_load = self
                        .plot_style_panel.active_plot_style
                        .as_ref()
                        .is_none_or(|table| !table.name.eq_ignore_ascii_case(&selected_style));

                    if needs_load {
                        let base =
                            crate::io::drawing_dir(&self.tabs[self.active_tab].scene.session.document);
                        match crate::io::plot_style::PlotStyleTable::load_named_at(
                            &selected_style,
                            base,
                        ) {
                            Ok(table) => {
                                self.report_plot_style_warnings(&table);
                                self.plot_style_panel.active_plot_style = Some(table);
                                self.plot_ui.plot_dialog.style_missing = false;
                                self.plot_ui.plot_dialog.style_error = None;
                            }
                            Err(error) => {
                                self.plot_ui.plot_dialog.style_missing = true;
                                self.command_line.push_error(&error);
                                self.plot_ui.plot_dialog.style_error = Some(error);
                                return Task::none();
                            }
                        }
                    }
                }
                // Initialise edit buffers for ACI 1.
                self.plot_style_panel.plotstyle_panel_aci = 1;
                self.plot_style_panel.plotstyle_keys_active = true;
                self.plot_style_panel.plotstyle_list_view = None;
                let entry = self
                    .plot_style_panel.active_plot_style
                    .as_ref()
                    .and_then(|t| t.aci_entries.get(1));
                self.plot_style_panel.ps_color_buf = entry
                    .and_then(|e| {
                        e.color
                            .map(|[r, g, b]| format!("#{:02X}{:02X}{:02X}", r, g, b))
                    })
                    .unwrap_or_default();
                self.plot_style_panel.ps_lineweight_buf = entry
                    .map(|e| e.lineweight.to_string())
                    .unwrap_or("255".into());
                self.plot_style_panel.ps_screening_buf = entry
                    .map(|e| e.screening.to_string())
                    .unwrap_or("100".into());
                // When launched from PLOT, preserve the parent dialog so the Plot Style
                // editor can appear above it instead of replacing it.
                if self.active_modal == Some(super::super::ModalKind::Plot) {
                    self.plot_style_panel.plotstyle_parent_plot_geometry =
                        Some((self.modal_frame.modal_offset, self.modal_frame.modal_resize));

                    // The child editor starts with its own centred geometry.
                    self.reset_modal_geometry();
                } else {
                    // Direct command launch: Plotstyle is a normal standalone modal.
                    self.plot_style_panel.plotstyle_parent_plot_geometry = None;
                }

                self.active_modal = Some(super::super::ModalKind::Plotstyle);
                self.plot_style_panel.plotstyle_panel_baseline = Some(self.plot_style_panel.active_plot_style.clone());
                Task::none()
            }
            PlotMsg::StylePanelClose => {
                self.close_active_modal();
                Task::none()
            }
            PlotMsg::StylePanelSelectAci(aci) => {
                self.plot_style_panel.plotstyle_panel_aci = aci;
                self.plot_style_panel.plotstyle_keys_active = true;
                let entry = self
                    .plot_style_panel.active_plot_style
                    .as_ref()
                    .and_then(|t| t.aci_entries.get(aci as usize));
                self.plot_style_panel.ps_color_buf = entry
                    .and_then(|e| {
                        e.color
                            .map(|[r, g, b]| format!("#{:02X}{:02X}{:02X}", r, g, b))
                    })
                    .unwrap_or_default();
                self.plot_style_panel.ps_lineweight_buf = entry
                    .map(|e| e.lineweight.to_string())
                    .unwrap_or("255".into());
                self.plot_style_panel.ps_screening_buf = entry
                    .map(|e| e.screening.to_string())
                    .unwrap_or("100".into());
                Task::none()
            }
            PlotMsg::StyleListScrolled(view) => {
                self.plot_style_panel.plotstyle_list_view = Some(view);
                Task::none()
            }
            // An edit field keeps the arrows until a color is picked again.
            PlotMsg::StylePanelColorBuf(s) => {
                self.plot_style_panel.plotstyle_keys_active = false;
                self.plot_style_panel.ps_color_buf = s;
                self.on_plot_style_panel_apply()
            }
            PlotMsg::StylePanelLwBuf(s) => {
                self.plot_style_panel.plotstyle_keys_active = false;
                self.plot_style_panel.ps_lineweight_buf = s;
                self.on_plot_style_panel_apply()
            }
            PlotMsg::StylePanelLwSet(index) => {
                self.plot_style_panel.ps_lineweight_buf = index.to_string();
                self.on_plot_style_panel_apply()
            }
            PlotMsg::StylePanelScreenBuf(s) => {
                self.plot_style_panel.plotstyle_keys_active = false;
                self.plot_style_panel.ps_screening_buf = s;
                self.on_plot_style_panel_apply()
            }
            PlotMsg::StylePanelApply => self.on_plot_style_panel_apply(),
            PlotMsg::StylePanelSaveDirect => {
                if self.plot_style_panel.active_plot_style.is_none() {
                    self.command_line.push_error(
                        crate::t!("No plot style table loaded. Load or create one first.").as_ref(),
                    );
                    return Task::none();
                }

                #[cfg(not(target_arch = "wasm32"))]
                {
                    let table = self.plot_style_panel.active_plot_style.as_ref().expect("checked above");
                    let table_name = table.name.clone();

                    let result = crate::io::plot_style::ensure_plot_styles_dir().and_then(|dir| {
                        let path = dir.join(&table_name);
                        table.save(&path)?;
                        Ok(path)
                    });

                    match result {
                        Ok(path) => {
                            self.plot_ui.plot_dialog.style_name = table_name;
                            self.plot_ui.plot_dialog.style_missing = false;
                            self.plot_ui.plot_dialog.plot_styles =
                                crate::io::plot_style::available_table_names();
                            self.tabs[self.active_tab]
                                .scene
                                .invalidate_display_plot_style();
                            self.commit_plotstyle_panel_baseline();

                            self.command_line.push_output(
                                crate::tf!("Plot style table saved to \"{}\".", path.display())
                                    .as_ref(),
                            );
                        }
                        Err(error) => {
                            self.command_line
                                .push_error(crate::tf!("Save error: {error}").as_ref());
                        }
                    }

                    Task::none()
                }

                #[cfg(target_arch = "wasm32")]
                {
                    // Browsers cannot overwrite a local file directly, so fall back
                    // to the existing Save As flow.
                    self.on_plot_style_panel_save()
                }
            }
            PlotMsg::StylePanelSave => self.on_plot_style_panel_save(),
            PlotMsg::StylePanelSavePath(Some(path)) => {
                let path = if path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("ctb"))
                {
                    path
                } else {
                    path.with_extension("ctb")
                };
                if let Some(table) = &self.plot_style_panel.active_plot_style {
                    match table.save(&path) {
                        Ok(()) => {
                            let name = path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            if let Some(table) = self.plot_style_panel.active_plot_style.as_mut() {
                                table.name = name.clone();
                            }
                            self.plot_ui.plot_dialog.style_name = name;
                            self.plot_ui.plot_dialog.style_missing = false;
                            self.plot_ui.plot_dialog.plot_styles =
                                crate::io::plot_style::available_table_names();
                            self.tabs[self.active_tab]
                                .scene
                                .invalidate_display_plot_style();
                            self.commit_plotstyle_panel_baseline();
                            self.command_line.push_output(
                                crate::tf!("Plot style table saved to \"{}\".", path.display())
                                    .as_ref(),
                            );
                        }
                        Err(e) => self
                            .command_line
                            .push_error(crate::tf!("Save error: {e}").as_ref()),
                    }
                }
                Task::none()
            }
            PlotMsg::StylePanelSavePath(None) => Task::none(),
        }
    }
}
