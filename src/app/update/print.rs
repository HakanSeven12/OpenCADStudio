//! How the application handles `PrintMsg`, the messages of `crate::ui::window::print_all`.

use super::*;
use crate::ui::window::print_all::PrintMsg;

impl OpenCADStudio {
    pub(super) fn update_print(&mut self, msg: PrintMsg) -> Task<Message> {
        match msg {
            PrintMsg::AllOpen => self.on_print_all_open(),
            PrintMsg::AllToggle(name) => {
                if let Some((_, selected)) = self
                    .print_all.print_all_layouts
                    .iter_mut()
                    .find(|(layout, _)| layout == &name)
                {
                    *selected = !*selected;
                }
                Task::none()
            }
            PrintMsg::AllSelectAll => {
                for (_, selected) in &mut self.print_all.print_all_layouts {
                    *selected = true;
                }
                Task::none()
            }
            PrintMsg::AllSelectNone => {
                for (_, selected) in &mut self.print_all.print_all_layouts {
                    *selected = false;
                }
                Task::none()
            }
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
        }
    }
}
