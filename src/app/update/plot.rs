//! How the application handles plotting, printing and page setup import.

use super::*;
use crate::ui::window::plot::PlotMsg;
use crate::ui::window::print_all::PrintMsg;
use crate::app::{Message, OpenCADStudio};
use crate::ui::window::plot::{PageSetupImportDraft, PageSetupImportMsg, PlotDlgMsg};
use iced::Task;
use std::path::{Path, PathBuf};
use crate::ui::messages::FileImportMsg;

// ── plot ──
// How the application handles `PlotMsg`, the messages of `crate::ui::window::plot`.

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
                self.plot_style_panel.plotstyle_panel_named = Some("Normal".into());
                self.refresh_plot_style_buffers();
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
                // Start on ACI 1, or a named table's Normal style.
                self.plot_style_panel.plotstyle_panel_aci = 1;
                self.plot_style_panel.plotstyle_panel_named = Some("Normal".into());
                self.plot_style_panel.plotstyle_keys_active = true;
                self.plot_style_panel.plotstyle_list_view = None;
                self.refresh_plot_style_buffers();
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
                self.refresh_plot_style_buffers();
                Task::none()
            }
            PlotMsg::StylePanelSelectNamed(name) => {
                self.plot_style_panel.plotstyle_panel_named = Some(name);
                self.refresh_plot_style_buffers();
                Task::none()
            }
            PlotMsg::StylePanelNewNameBuf(name) => {
                self.plot_style_panel.plotstyle_keys_active = false;
                self.plot_style_panel.ps_new_style_buf = name;
                Task::none()
            }
            PlotMsg::StylePanelAddNamed => self.on_plot_style_add_named(),
            PlotMsg::StylePanelDeleteNamed => self.on_plot_style_delete_named(),
            PlotMsg::StylePanelEntryEdit(edit) => {
                self.plot_style_panel.plotstyle_keys_active = false;
                self.on_plot_style_entry_edit(edit)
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
                let extension = if self
                    .plot_style_panel
                    .active_plot_style
                    .as_ref()
                    .is_some_and(|table| table.is_stb)
                {
                    "stb"
                } else {
                    "ctb"
                };
                let path = if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(extension))
                {
                    path
                } else {
                    path.with_extension(extension)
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

// ── print ──
// How the application handles `PrintMsg`, the messages of `crate::ui::window::print_all`.

impl OpenCADStudio {
    pub(super) fn update_print(&mut self, msg: PrintMsg) -> Task<Message> {
        let Some(msg) = self.print_all.edit(msg) else {
            return Task::none();
        };
        match msg {
            PrintMsg::AllOpen => self.on_print_all_open(),
            PrintMsg::AllOptions => self.on_print_all_options(),
            PrintMsg::AllPdf => {
                let i = self.active_tab;
                // DXEVAL: publishing compares extraction tables as it starts.
                if let Some(task) = self.evaluate_extraction_tables(
                    i,
                    crate::app::commands::extraction_eval::EVENT_PUBLISH,
                    Some(Message::Print(PrintMsg::AllPdf)),
                ) {
                    return task;
                }
                let stem = self.tabs[i]
                    .current_path
                    .as_deref()
                    .and_then(|path| path.file_stem())
                    .map(|name| format!("{}_layouts", name.to_string_lossy()))
                    .unwrap_or_else(|| "drawing_layouts".into());
                #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
                {
                    let Some(window_id) = self.windows.main_window else {
                        return Task::done(Message::Print(PrintMsg::AllPdfPath(None)));
                    };
                    iced::window::run(window_id, move |parent| {
                        crate::output::pdf_export::pick_plot_path_owned(
                            stem,
                            parent,
                            crate::output::pdf_export::PlotFileKind::Pdf,
                        )
                    })
                    .map(|v0| Message::Print(PrintMsg::AllPdfPath(v0)))
                }
                #[cfg(target_os = "windows")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_async(
                            stem,
                            crate::output::pdf_export::PlotFileKind::Pdf,
                        ),
                        |v0| Message::Print(PrintMsg::AllPdfPath(v0)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_owned(stem),
                        |v0| Message::Print(PrintMsg::AllPdfPath(v0)),
                    )
                }
            }
            PrintMsg::AllPdfTo(path) => {
                // DXEVAL: publishing compares extraction tables as it starts.
                match self.evaluate_extraction_tables(
                    self.active_tab,
                    crate::app::commands::extraction_eval::EVENT_PUBLISH,
                    Some(Message::Print(PrintMsg::AllPdfTo(path.clone()))),
                ) {
                    Some(task) => task,
                    None => self.on_print_all_pdf_path_some(path),
                }
            }
            PrintMsg::AllPdfPath(None) => Task::none(),
            PrintMsg::AllPdfPath(Some(path)) => {
                self.on_print_all_pdf_path_some(path)
            }
            PrintMsg::AllPrint => {
                // DXEVAL: publishing compares extraction tables as it starts.
                match self.evaluate_extraction_tables(
                    self.active_tab,
                    crate::app::commands::extraction_eval::EVENT_PUBLISH,
                    Some(Message::Print(PrintMsg::AllPrint)),
                ) {
                    Some(task) => task,
                    None => self.on_print_all_print(),
                }
            }
            PrintMsg::AllFinished(result) => {
                match result {
                    Ok(message) => self.command_line.push_info(&message),
                    Err(error) => {
                        self.command_line.push_error(&error);
                        if self.active_modal.is_none()
                            && !self.dialog_open(super::super::ModalKind::PrintAll)
                        {
                            self.active_modal = Some(super::super::ModalKind::PrintAll);
                            self.reset_modal_geometry();
                        }
                    }
                }
                Task::none()
            }
            PrintMsg::ToPrinter => self.on_print_to_printer(),
            PrintMsg::Result(Ok(printer)) => {
                self.command_line
                    .push_info(crate::tf!("Sent to printer: {printer}").as_ref());
                Task::none()
            }
            PrintMsg::Result(Err(e)) => {
                self.command_line
                    .push_error(crate::tf!("Print failed: {e}").as_ref());
                Task::none()
            }
            // `PrintAll::edit` applied the rest.
            _ => Task::none(),
        }
    }
}

// ── page_setup_import ──
// Importing named page setups from another drawing (`PSETUPIN`): the "Import…" chooser of the Plot dialog and the command that drives the same path from the command line.

/// Read the named page setups of the drawing at `path` off the UI thread.
/// The result names the file the way the chooser shows it.
fn read_page_setups_task(path: PathBuf) -> Task<Message> {
    super::file::background_task(
        crate::t!("Page setup import"),
        move || {
            let file = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            crate::io::load_file(&path)
                .map(|document| (file, crate::scene::document_page_setups(&document)))
        },
        |result| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Import(PageSetupImportMsg::Loaded(result)))),
    )
}

impl OpenCADStudio {
    pub(super) fn on_page_setup_import(&mut self, msg: PageSetupImportMsg) -> Task<Message> {
        match msg {
            PageSetupImportMsg::Pick => Task::perform(
                async {
                    let handle = crate::sys::FileDialog::new()
                        .set_title(crate::t!("Select Drawing to Import Page Setups From").as_ref())
                        .add_filter(
                            crate::t!("Drawings and templates").as_ref(),
                            &["dwg", "dxf", "dwt", "DWG", "DXF", "DWT"],
                        )
                        .pick_file()
                        .await;
                    handle.map(|h| crate::sys::handle_path(&h))
                },
                |picked| match picked {
                    Some(path) => Message::FileImport(FileImportMsg::PageSetupImportFile(path)),
                    None => Message::Noop,
                },
            ),
            PageSetupImportMsg::Loaded(result) => {
                self.plot_ui.plot_dialog.import_draft = Some(match result {
                    Ok((file, setups)) => PageSetupImportDraft {
                        file,
                        setups: setups
                            .into_iter()
                            .map(|(name, ps)| (name, ps, true))
                            .collect(),
                        error: None,
                    },
                    Err(error) => PageSetupImportDraft {
                        file: String::new(),
                        setups: Vec::new(),
                        error: Some(error),
                    },
                });
                Task::none()
            }
            PageSetupImportMsg::Toggle(name) => {
                if let Some(draft) = self.plot_ui.plot_dialog.import_draft.as_mut() {
                    draft.toggle(&name);
                }
                Task::none()
            }
            PageSetupImportMsg::All(on) => {
                if let Some(draft) = self.plot_ui.plot_dialog.import_draft.as_mut() {
                    draft.tick_all(on);
                }
                Task::none()
            }
            PageSetupImportMsg::Apply => {
                let Some(draft) = self.plot_ui.plot_dialog.import_draft.take() else {
                    return Task::none();
                };
                let chosen: Vec<(String, crate::scene::StoredPageSetup)> = draft
                    .selected()
                    .map(|(name, ps)| (name.to_string(), ps.clone()))
                    .collect();
                let imported = self.import_page_setups(chosen);
                if let Some(first) = imported.first() {
                    let first = first.clone();
                    self.select_page_setup(&first);
                }
                Task::none()
            }
            PageSetupImportMsg::Cancel => {
                self.plot_ui.plot_dialog.import_draft = None;
                Task::none()
            }
        }
    }

    /// A drawing was picked for import: read it in the background; the
    /// chooser appears in the Plot dialog once it is read.
    pub(super) fn on_page_setup_import_file(&mut self, path: PathBuf) -> Task<Message> {
        // The chooser lives in the Plot dialog; open it if the import was
        // started from the command line.
        let open = if self.dialog_open(crate::app::ModalKind::Plot) {
            Task::none()
        } else {
            self.on_plot_dialog_open()
        };
        Task::batch([open, read_page_setups_task(path)])
    }

    /// Bring the given setups into the drawing, replacing same-named ones,
    /// as one undoable step. Returns the names imported.
    pub(super) fn import_page_setups(
        &mut self,
        setups: Vec<(String, crate::scene::StoredPageSetup)>,
    ) -> Vec<String> {
        if setups.is_empty() {
            return Vec::new();
        }
        let i = self.active_tab;
        self.push_undo_snapshot(i, "PSETUPIN");
        let mut replaced = 0usize;
        let existing = self.tabs[i].scene.page_setup_names();
        let mut names = Vec::with_capacity(setups.len());
        for (name, ps) in setups {
            if existing.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                replaced += 1;
            }
            self.tabs[i].scene.import_page_setup(&name, ps);
            names.push(name);
        }
        self.tabs[i].dirty = true;
        self.refresh_page_setups();
        let count = names.len();
        self.command_line.push_output(
            crate::tf!("PSETUPIN: {count} page setup(s) imported, {replaced} replaced.").as_ref(),
        );
        names
    }

    /// `PSETUPIN` / `-PSETUPIN`: with no file, ask for one and offer its
    /// setups in the Plot dialog; with `<file> *` or `<file> name,name`
    /// import those straight away; with just `<file>` open the chooser on it.
    pub(in crate::app) fn on_psetupin(&mut self, args: &str) -> Task<Message> {
        let args = args.trim();
        if args.is_empty() {
            return self.on_page_setup_import(PageSetupImportMsg::Pick);
        }
        // The file may carry spaces; the setup list, when given, is the last
        // word (`*` or a comma-separated list without spaces), so the
        // arguments are a file followed by names only when what precedes the
        // last word is itself a file.
        let (file, names) = match args.rsplit_once(char::is_whitespace) {
            Some((file, names)) if Path::new(file.trim()).is_file() => {
                (file.trim(), Some(names.trim()))
            }
            _ => (args, None),
        };
        let path = PathBuf::from(file);
        let Some(names) = names else {
            return self.on_page_setup_import_file(path);
        };
        let available = match crate::io::load_file(&path) {
            Ok(document) => crate::scene::document_page_setups(&document),
            Err(error) => {
                self.command_line
                    .push_error(crate::tf!("PSETUPIN: {error}").as_ref());
                return Task::none();
            }
        };
        let chosen: Vec<(String, crate::scene::StoredPageSetup)> = if names == "*" {
            available
        } else {
            let wanted: Vec<&str> = names.split(',').map(str::trim).collect();
            let mut chosen = Vec::new();
            for want in wanted {
                match available.iter().find(|(n, _)| n.eq_ignore_ascii_case(want)) {
                    Some(found) => chosen.push(found.clone()),
                    None => self.command_line.push_error(
                        crate::tf!("PSETUPIN: no page setup named \"{want}\" in {file}.").as_ref(),
                    ),
                }
            }
            chosen
        };
        if chosen.is_empty() {
            self.command_line
                .push_info(crate::tf!("PSETUPIN: nothing to import from {file}.").as_ref());
            return Task::none();
        }
        self.import_page_setups(chosen);
        Task::none()
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod page_setup_import_tests {
    use crate::ui::messages::LayoutMsg;
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::window::plot::{PageSetupImportMsg as I, PlotDlgMsg};

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/plot/page-setups-metric.dxf"
    );

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
        app
    }

    fn last_line(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .last()
            .map(|line| line.text.clone())
            .unwrap_or_default()
    }

    /// The fixture's page setups as the chooser would hold them, read
    /// through the same document reader the command uses.
    fn fixture_setups() -> Vec<(String, crate::scene::StoredPageSetup)> {
        let document = crate::io::load_file(std::path::Path::new(FIXTURE)).unwrap();
        crate::scene::document_page_setups(&document)
    }

    #[test]
    fn the_fixture_reader_lists_its_named_page_setups() {
        // The fixture carries its page setups on the layouts, not as named
        // setups; a drawing with named ones lists them in dictionary order.
        assert!(fixture_setups().is_empty());
        let mut app = app();
        let i = app.active_tab;
        let ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
        app.tabs[i].scene.page_setup_save("Site", ps.clone());
        app.tabs[i].scene.page_setup_save("Detail", ps);
        let names: Vec<String> = crate::scene::document_page_setups(&app.tabs[i].scene.session.document)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["Site", "Detail"]);
    }

    #[test]
    fn psetupin_imports_named_setups_from_a_saved_drawing() {
        use document::objects::PlotRotation;
        // Author a source drawing with two named setups and save it.
        let dir = std::env::temp_dir().join(format!("ocs-psetupin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.dxf");
        {
            let mut app = app();
            let i = app.active_tab;
            let mut ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
            ps.printer_name = "DWG To PDF.pc3".into();
            ps.paper_size = "ISO_A3_(297.00_x_420.00_MM)".into();
            ps.paper_width = 297.0;
            ps.paper_height = 420.0;
            ps.rotation = PlotRotation::Degrees90;
            ps.plot_view_handle = document::Handle::new(0xBEEF);
            app.tabs[i].scene.page_setup_save("Site", ps.clone());
            ps.paper_size = "ISO_A2_(420.00_x_594.00_MM)".into();
            app.tabs[i].scene.page_setup_save("Overview", ps);
            let save = serde_json::json!({"op":"save","path":source}).to_string();
            let reply = app.automation_op(&save);
            assert_eq!(reply["ok"], true, "{reply}");
        }
        let mut app = app();
        let i = app.active_tab;
        // One named setup already exists under a name the file also has.
        let own = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
        app.tabs[i].scene.page_setup_save("Site", own);
        // `*` imports everything, replacing the same-named one.
        let _ = app.run_command_line(&format!("PSETUPIN {} *", source.display()));
        // The report is translated on localized systems; the counts are not.
        let report = last_line(&app);
        assert!(report.starts_with("PSETUPIN"), "{report}");
        assert!(report.contains('2') && report.contains('1'), "{report}");
        let names = app.tabs[i].scene.page_setup_names();
        assert_eq!(names, ["Site", "Overview"]);
        let site = app.tabs[i].scene.page_setup_get("Site").unwrap();
        assert_eq!(site.paper_size, "ISO_A3_(297.00_x_420.00_MM)");
        assert_eq!(site.rotation, PlotRotation::Degrees90);
        assert!(
            site.plot_view_handle.is_null(),
            "foreign handles are dropped"
        );
        assert!(app.tabs[i].dirty);
        // Undo takes the whole import back.
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        let names = app.tabs[i].scene.page_setup_names();
        assert_eq!(names, ["Site"]);
        assert_ne!(
            app.tabs[i].scene.page_setup_get("Site").unwrap().paper_size,
            "ISO_A3_(297.00_x_420.00_MM)"
        );
        // A name list imports just those and reports the unknown ones.
        let _ = app.run_command_line(&format!("PSETUPIN {} Overview,Nothing", source.display()));
        assert_eq!(app.tabs[i].scene.page_setup_names(), ["Site", "Overview"]);
        // A missing file is an error, not a crash.
        let _ = app.run_command_line("PSETUPIN /nowhere/at/all.dwg *");
        assert!(last_line(&app).starts_with("PSETUPIN:"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_chooser_imports_the_ticked_setups_and_selects_the_first() {
        let mut app = app();
        let i = app.active_tab;
        let ps = app.tabs[i].scene.session.plot_settings_for("Layout1").unwrap();
        let _ = app.on_plot_dialog_open();
        let setups = ["A", "B", "C"]
            .into_iter()
            .map(|name| {
                let setup = crate::scene::StoredPageSetup {
                    settings: ps.clone(),
                    transparency: name == "C",
                };
                (name.to_string(), setup)
            })
            .collect();
        let loaded = Ok(("other.dwg".to_string(), setups));
        let _ = app.on_plot_dlg(PlotDlgMsg::Import(I::Loaded(loaded)));
        let draft = app.plot_ui.plot_dialog.import_draft.as_ref().expect("chooser open");
        assert_eq!(draft.file, "other.dwg");
        assert_eq!(
            draft.selected().count(),
            3,
            "everything ticked to start with"
        );
        let _ = app.on_plot_dlg(PlotDlgMsg::Import(I::All(false)));
        assert_eq!(
            app.plot_ui.plot_dialog
                .import_draft
                .as_ref()
                .unwrap()
                .selected()
                .count(),
            0
        );
        let _ = app.on_plot_dlg(PlotDlgMsg::Import(I::Toggle("B".into())));
        let _ = app.on_plot_dlg(PlotDlgMsg::Import(I::Toggle("C".into())));
        let _ = app.on_plot_dlg(PlotDlgMsg::Import(I::Apply));
        assert!(
            app.plot_ui.plot_dialog.import_draft.is_none(),
            "Apply closes the chooser"
        );
        assert_eq!(app.tabs[i].scene.page_setup_names(), ["B", "C"]);
        let plots_transparency = |name| {
            let setup = app.tabs[i].scene.page_setup_get(name).unwrap();
            crate::scene::plot_transparency(&app.tabs[i].scene.session.document, setup.handle)
        };
        assert!(!plots_transparency("B") && plots_transparency("C"));
        assert_eq!(app.plot_ui.plot_dialog.selected_setup, "B");
        assert!(app.plot_ui.plot_dialog.page_setups.iter().any(|name| name == "C"));
        // A failed read shows its reason in the chooser; Cancel closes it.
        let _ = app.on_plot_dlg(PlotDlgMsg::Import(I::Loaded(Err("unreadable".into()))));
        assert_eq!(
            app.plot_ui.plot_dialog
                .import_draft
                .as_ref()
                .unwrap()
                .error
                .as_deref(),
            Some("unreadable")
        );
        let _ = app.on_plot_dlg(PlotDlgMsg::Import(I::Cancel));
        assert!(app.plot_ui.plot_dialog.import_draft.is_none());
    }

    #[test]
    fn a_new_layout_opens_its_page_setup_when_the_option_is_on() {
        let mut app = app();
        let _ = app.update(Message::Layout(LayoutMsg::Create));
        assert_ne!(app.active_modal, Some(crate::app::ModalKind::Plot));
        let _ = app.update(Message::Options(crate::ui::window::options::OptionsMsg::PageSetupOnNewLayoutChanged(true)));
        assert!(
            app.current_config().plot.page_setup_on_new_layout,
            "persisted"
        );
        let _ = app.update(Message::Layout(LayoutMsg::Create));
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::Plot));
        assert_eq!(app.plot_ui.plot_dialog.selected_setup, "*Layout3*");
    }
}
