//! The Plot and Page Setup windows.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn on_plot_dialog_open(&mut self) -> Task<Message> {
        use crate::io::paper_catalog::Orientation;
        self.plot_ui.plot_preview_alone = false;
        // For the open layout, unless the one who opens it says for which.
        self.plot_ui.setup_layouts = None;

        let cur = self.tabs[self.active_tab].scene.session.current_layout.clone();
        let same_context = self
            .plot_ui.plot_prev_context
            .as_ref()
            .is_some_and(|(tab, layout)| *tab == self.active_tab && layout == &cur)
            && self.plot_ui.plot_context_setup == self.stored_page_setup(&cur);

        let previous = self.plot_ui.plot_dialog.clone();

        let scales: Vec<(String, f64)> = self.tabs[self.active_tab]
            .scene
            .scale_list()
            .into_iter()
            .map(|(name, _, factor)| (name, factor))
            .collect();
        let one_to_one = scale_name_for_factor(&scales, 1.0)
            .or_else(|| scales.first().map(|(name, _)| name.clone()))
            .unwrap_or_else(|| "1:1".into());
        let paper_space = self.tabs[self.active_tab].scene.session.current_layout != "Model";
        let plot_views = self.tabs[self.active_tab]
            .scene
            .session.document
            .views
            .iter()
            .filter(|view| view.paper_space == paper_space)
            .map(|view| view.name.clone())
            .collect();
        // Keep session-only choices while loading drawing fields from the layout.
        let d = &mut self.plot_ui.plot_dialog;
        match crate::output::print_to_printer::list_printers() {
            Ok(printers) => {
                d.printers = printers;
                d.printers_error = None;
            }
            Err(error) => {
                d.printers = Vec::new();
                d.printers_error = Some(error);
            }
        }
        d.default_printer = crate::output::plot_device::default_printer_name();
        d.plot_styles = crate::io::plot_style::available_table_names();
        d.scales = scales;
        d.plot_views = plot_views;
        if d.scale.eq_ignore_ascii_case("fit") {
            d.fit_to_paper = true;
            d.scale_lw = false;
            d.scale = one_to_one.clone();
        } else if !d.scales.iter().any(|(name, _)| name == &d.scale) {
            d.scale = one_to_one.clone();
        }
        d.paper_space = paper_space;
        d.paper = self.plot_ui.plot_paper.canonical.to_string();
        (d.paper_width_mm, d.paper_height_mm) = self.plot_ui.plot_paper.sheet_mm(self.plot_ui.plot_orientation);
        d.orientation = match self.plot_ui.plot_orientation {
            Orientation::Portrait => "Portrait",
            Orientation::Landscape => "Landscape",
        }
        .to_string();
        Self::settle_plot_choice_names(d);
        d.style_name = self
            .plot_style_panel.active_plot_style
            .as_ref()
            .map(|t| t.name.clone())
            .unwrap_or_default();
        d.style_missing = false;
        self.plot_ui.plot_dialog.name_input = None;
        self.plot_ui.plot_dialog.name_rename = false;
        if self.plot_ui.plot_dialog.fit_to_paper {
            self.plot_ui.plot_dialog.scale_lw = false;
        }
        self.refresh_page_setups();
        if let Some(error) = self.plot_ui.plot_dialog.printers_error.clone() {
            self.command_line
                .push_warning(crate::tf!("Could not list printers: {error}").as_ref());
        }
        self.plot_ui.plot_prev = Some(previous.clone());
        let layout_entry = format!("*{cur}*");

        if same_context {
            self.resume_plot_dialog(&previous);
        } else {
            // First open for this tab/layout: seed the editor from its actual
            // page setup. An explicit setup selection later still uses
            // `select_page_setup` and therefore intentionally replaces fields.
            //
            // Keep the chosen output device when a drawing page setup does not
            // name one of its own.
            let kept_printer = self.plot_ui.plot_dialog.printer.clone();
            let kept_to_file = self.plot_ui.plot_dialog.to_file;

            if self.tabs[self.active_tab]
                .scene
                .session.plot_settings_for(&cur)
                .is_some()
            {
                self.select_page_setup(&layout_entry);
            } else {
                self.select_page_setup(crate::ui::window::plot::SETUP_PREV);
            }

            let setup_named_a_device =
                self.plot_ui.plot_dialog.printer.is_some() || self.plot_ui.plot_dialog.to_file;
            if !setup_named_a_device {
                self.plot_ui.plot_dialog.printer = kept_printer;
                self.plot_ui.plot_dialog.to_file = kept_to_file;
            }
        }

        self.plot_ui.plot_prev_context = Some((self.active_tab, cur.clone()));
        self.plot_ui.plot_context_setup = self.stored_page_setup(&cur);
        // A persisted plot window (saved with the dialog settings) restores
        // across sessions; a freshly loaded one wins so the two stay in sync.
        if self.plot_ui.plot_window.is_none() {
            self.plot_ui.plot_window = self.plot_ui.plot_dialog.window;
        } else {
            self.plot_ui.plot_dialog.window = self.plot_ui.plot_window;
        }
        if self.plot_ui.plot_dialog.scale.eq_ignore_ascii_case("fit") {
            self.plot_ui.plot_dialog.fit_to_paper = true;
            self.plot_ui.plot_dialog.scale = one_to_one.clone();
        } else if !self
            .plot_ui.plot_dialog
            .scales
            .iter()
            .any(|(name, _)| name == &self.plot_ui.plot_dialog.scale)
        {
            self.plot_ui.plot_dialog.scale = one_to_one;
        }
        if self.plot_ui.plot_dialog.fit_to_paper {
            self.plot_ui.plot_dialog.scale_lw = false;
        }
        // A model-space plot cannot use the paper-only Layout area.
        if cur == "Model" && self.plot_ui.plot_dialog.area == "Layout" {
            self.plot_ui.plot_dialog.area = "Window".into();
            self.normalize_common_plot_dialog();
        }
        self.active_modal = Some(crate::app::ModalKind::Plot);
        // Loading printer capabilities is informational when Plot merely
        // opens. It must not replace the sheet stored in the drawing.
        self.request_printer_media(false)
    }

    /// Reopen Plot for the same drawing and layout, as the user left it.
    fn resume_plot_dialog(&mut self, previous: &crate::ui::window::plot::PlotDialogState) {
        // #1654: reopening Plot for the same drawing/layout must keep the
        // values the user just edited. The layout page setup is the initial
        // seed, not something that should overwrite paper, scale, CTB,
        // orientation, area and output choices on every Ctrl+P.
        //
        // `copy_settings_from` deliberately leaves refreshed runtime lists
        // (printers, media, scales, page setups, etc.) untouched.
        self.plot_ui.plot_dialog.copy_settings_from(previous);
        self.plot_ui.plot_dialog.selected_setup = previous.selected_setup.clone();

        // A custom ratio such as 1:3 may not exist in the drawing's named
        // scale list. select_page_setup() normally adds it while loading a
        // PlotSettings, but same-context reopening intentionally skips that
        // reload. Keep the restored custom scale available to the picker so
        // the validation below does not collapse it to 1:1.
        if !self.plot_ui.plot_dialog.fit_to_paper
            && !self
                .plot_ui.plot_dialog
                .scales
                .iter()
                .any(|(name, _)| name == &self.plot_ui.plot_dialog.scale)
        {
            let factor = plot_dialog_scale_factor(&self.plot_ui.plot_dialog);

            if factor.is_finite() && factor > 0.0 {
                let name = self.plot_ui.plot_dialog.scale.clone();
                self.plot_ui.plot_dialog.scales.push((name, factor));
                self.plot_ui.plot_dialog.scales.sort_by(|a, b| a.1.total_cmp(&b.1));
            }
        }
    }

    /// Bring the names of the quality and shade choices of older settings to
    /// those of the lists.
    fn settle_plot_choice_names(d: &mut crate::ui::window::plot::PlotDialogState) {
        d.quality = match d.quality.as_str() {
            "Low" | "Draft" => "Low",
            "High" | "Presentation" | "Maximum" | "Custom" => "High",
            _ => "Normal",
        }
        .into();
        d.shade = match d.shade.as_str() {
            "Wireframe" => "2D Wireframe",
            value if value.starts_with("As displayed") => "As displayed",
            "2D Wireframe"
            | "3D Wireframe"
            | "Hidden Line"
            | "Flat Shaded"
            | "Gouraud Shaded"
            | "Flat Shaded + Edges"
            | "Gouraud Shaded + Edges" => d.shade.as_str(),
            _ => "As displayed",
        }
        .into();
    }

    /// The inline custom-sheet editor of the Plot dialog. A sheet is added
    /// to (or replaced in) the persisted list under its media name and
    /// selected at once; the list is saved immediately so it survives a
    /// crash the way a plotter configuration would.
    pub(in crate::app) fn on_custom_paper_msg(&mut self, msg: crate::ui::window::plot::CustomPaperMsg) {
        use crate::ui::window::plot::{CustomPaperDraft, CustomPaperMsg as C, MarginSide};
        let d = &mut self.plot_ui.plot_dialog;
        match msg {
            C::Open => {
                let paper = plot_dialog_paper(d);
                let existing = d
                    .custom_papers
                    .iter()
                    .find(|custom| custom.canonical() == paper.canonical);
                let margins = match existing {
                    Some(custom) => custom.margins_mm(),
                    None => plot_dialog_device(d).margins_mm(&paper, &d.custom_papers),
                };
                let mut draft = CustomPaperDraft::from_paper(&paper, margins);
                // A catalogue sheet is only the starting size; the new sheet
                // gets its own name (the source application's generic one when left blank).
                if existing.is_none() {
                    draft.name.clear();
                }
                d.custom_editor = Some(draft);
            }
            C::Cancel => d.custom_editor = None,
            C::Name(value) => Self::edit_custom_draft(d, |draft| draft.name = value),
            C::Width(value) => Self::edit_custom_draft(d, |draft| draft.width = value),
            C::Height(value) => Self::edit_custom_draft(d, |draft| draft.height = value),
            C::Units(value) => Self::edit_custom_draft(d, |draft| draft.inches = value == "Inches"),
            C::Margin(side, value) => Self::edit_custom_draft(d, |draft| {
                let index = match side {
                    MarginSide::Left => 0,
                    MarginSide::Bottom => 1,
                    MarginSide::Right => 2,
                    MarginSide::Top => 3,
                };
                draft.margins[index] = value;
            }),
            C::Add => {
                let Some(draft) = d.custom_editor.as_mut() else {
                    return;
                };
                match draft.build() {
                    Ok(custom) => {
                        let canonical = custom.canonical();
                        d.custom_papers
                            .retain(|existing| existing.canonical() != canonical);
                        d.custom_papers.push(custom);
                        d.custom_editor = None;
                        d.paper = canonical;
                        let (w, h) = plot_dialog_sheet_mm(d);
                        d.paper_width_mm = w;
                        d.paper_height_mm = h;
                        self.save_config();
                    }
                    Err(error) => draft.error = Some(error),
                }
            }
            C::Remove => {
                let selected = plot_dialog_paper(d).canonical.into_owned();
                let before = d.custom_papers.len();
                d.custom_papers
                    .retain(|custom| custom.canonical() != selected);
                if d.custom_papers.len() != before {
                    self.save_config();
                }
            }
        }
    }

    pub(in crate::app) fn edit_custom_draft(
        d: &mut crate::ui::window::plot::PlotDialogState,
        edit: impl FnOnce(&mut crate::ui::window::plot::CustomPaperDraft),
    ) {
        if let Some(draft) = d.custom_editor.as_mut() {
            edit(draft);
            draft.error = None;
        }
    }

    /// Properties… for the selected printer.
    ///
    /// On CUPS platforms (Linux, macOS) the driver's options are listed in an
    /// in-line editor and applied to every job for that printer through
    /// `lp -o`. On Windows the system opens the driver's own printing
    /// preferences in its own process, and the print job honours what the
    /// user saves there. Without a named printer, or where the options
    /// cannot be listed, the platform's printer settings open instead.
    pub(in crate::app) fn on_printer_properties(&mut self) -> Task<Message> {
        // "Default" is a real printer: its preferences sheet is the one to
        // open, not the system's printer list.
        let chosen = self
            .plot_ui.plot_dialog
            .printer
            .clone()
            .or_else(|| self.plot_ui.plot_dialog.default_printer.clone());
        let Some(printer) = chosen.filter(|_| !self.plot_ui.plot_dialog.to_file) else {
            self.open_printer_settings(None);
            return Task::none();
        };
        #[cfg(target_os = "windows")]
        {
            // The driver's sheet is modal: it pumps messages itself until the
            // user closes it. Hosted on our event-loop thread it starves the
            // loop it is sharing, so the window stops painting and a core
            // spins. The system's own preferences process pumps its own
            // messages instead, which leaves ours free.
            self.open_printer_settings(Some(&printer));
            return Task::none();
        }
        #[allow(unreachable_code)]
        {
            self.plot_ui.plot_dialog.printer_editor = Some(crate::ui::window::plot::PrinterOptionsDraft {
                printer: printer.clone(),
                options: None,
                choices: Default::default(),
                error: None,
            });
            let name = printer.clone();
            background_task(
                crate::t!("Printer options"),
                move || crate::output::print_to_printer::printer_options(&printer),
                move |result| {
                    Message::Plot(PlotMsg::Dlg(crate::ui::window::plot::PlotDlgMsg::PrinterOptionsLoaded(
                        name, result,
                    )))
                },
            )
        }
    }

    /// The platform's printer settings surface: the driver's printing
    /// preferences for `printer`, or — without one — a settings panel on
    /// Linux, the printers control panel on Windows, System Settings on macOS.
    pub(in crate::app) fn open_printer_settings(&mut self, printer: Option<&str>) {
        match crate::output::print_to_printer::open_printer_properties(printer) {
            Ok(()) => self
                .command_line
                .push_info(crate::t!("Opened printer properties.").as_ref()),
            Err(error) => self.command_line.push_error(&error),
        }
    }

    pub(in crate::app) fn normalize_common_plot_dialog(&mut self) {
        self.plot_ui.plot_dialog.center = true;
        self.plot_ui.plot_dialog.offset_x = "0.0".into();
        self.plot_ui.plot_dialog.offset_y = "0.0".into();
        self.plot_ui.plot_dialog.fit_to_paper = true;
        self.plot_ui.plot_dialog.scale_lw = false;
    }

    /// Handle one edit / action from the Plot dialog.
    pub(in crate::app) fn on_plot_dlg(
        &mut self,
        msg: crate::ui::window::plot::PlotDlgMsg,
    ) -> Task<Message> {
        match msg {
            M::Close => self.on_plot_dlg_close(),
            M::Printer(s) => self.on_plot_dlg_printer(s),
            M::PrinterMedia(printer, caps) => self.on_plot_dlg_printer_media(printer, caps),
            M::CustomPaper(msg) => {
                self.on_custom_paper_msg(msg);
                Task::none()
            }
            M::PrinterProperties => self.on_printer_properties(),
            M::Import(msg) => self.on_page_setup_import(msg),
            M::PrinterOptionsLoaded(printer, result) => self.on_plot_dlg_printer_options_loaded(printer, result),
            M::PrinterOptionSet(key, choice) => {
                if let Some(draft) = self.plot_ui.plot_dialog.printer_editor.as_mut() {
                    draft.choices.insert(key, choice);
                }
                Task::none()
            }
            M::PrinterOptionsReset => self.on_plot_dlg_printer_options_reset(),
            M::PrinterOptionsApply => self.on_plot_dlg_printer_options_apply(),
            M::PrinterOptionsCancel => {
                self.plot_ui.plot_dialog.printer_editor = None;
                Task::none()
            }
            M::Paper(s) => self.on_plot_dlg_paper(s),
            M::Orientation(s) => self.on_plot_dlg_orientation(s),
            M::Area(s) => self.on_plot_dlg_area(s),
            M::Scale(s) => self.on_plot_dlg_scale(s),
            M::PaperUnits(s) => self.on_plot_dlg_paper_units(s),
            M::CustomScalePaper(s) => {
                self.plot_ui.plot_dialog.custom_scale_paper = s;
                self.adopt_custom_scale();
                Task::none()
            }
            M::CustomScaleDrawing(s) => {
                self.plot_ui.plot_dialog.custom_scale_drawing = s;
                self.adopt_custom_scale();
                Task::none()
            }
            M::Quality(s) => {
                self.plot_ui.plot_dialog.quality = s;
                Task::none()
            }
            M::OutputFolder(s) => {
                self.plot_ui.plot_dialog.output_folder = s.parse().unwrap_or(0);
                Task::none()
            }
            M::OutputName(s) => {
                self.plot_ui.plot_dialog.output_name = s.parse().unwrap_or(0);
                Task::none()
            }
            M::RasterDpi(s) => {
                self.plot_ui.plot_dialog.raster_dpi = s;
                Task::none()
            }
            M::VectorDpi(s) => {
                self.plot_ui.plot_dialog.vector_dpi = s;
                Task::none()
            }
            M::Shade(s) => {
                self.plot_ui.plot_dialog.shade = s;
                Task::none()
            }
            M::Copies(s) => {
                self.plot_ui.plot_dialog.copies = s;
                Task::none()
            }
            M::OffsetX(s) => {
                self.plot_ui.plot_dialog.offset_x = s;
                Task::none()
            }
            M::OffsetY(s) => {
                self.plot_ui.plot_dialog.offset_y = s;
                Task::none()
            }
            M::Flag(PlotFlag::OnlyCustomPapers) => self.on_plot_flag_only_custom_papers(),
            M::Flag(f) => self.on_plot_dlg_flag(f),
            M::LoadStyle => Task::done(Message::Plot(PlotMsg::StyleLoad)),
            M::SaveStyle => Task::done(Message::Plot(PlotMsg::StylePanelSave)),
            M::Style(name) => self.on_plot_dlg_style(name),
            M::PickWindow => self.on_plot_dlg_pick_window(),
            M::SelectSetup(name) => self.on_plot_dlg_select_setup(name),
            M::SetCurrent => {
                self.apply_page_setup_window();
                Task::none()
            }
            M::NewSetup => self.on_plot_dlg_new_setup(),
            M::CopySetup => self.on_plot_dlg_copy_setup(),
            M::RenameStart(name) => self.on_plot_dlg_rename_start(name),
            M::DeleteSetup => self.on_plot_dlg_delete_setup(),
            M::NameInput(s) => {
                self.plot_ui.plot_dialog.name_input = Some(s);
                Task::none()
            }
            M::NameCommit => self.on_plot_dlg_name_commit(),
            M::NameCancel => {
                self.plot_ui.plot_dialog.name_input = None;
                self.plot_ui.plot_dialog.name_rename = false;
                Task::none()
            }
            M::Preview => self.on_plot_dlg_commit(true),
            M::PreviewClose => {
                self.plot_ui.plot_preview = None;
                self.active_modal = self.modal_behind_preview();
                Task::none()
            }
            M::PreviewFit => {
                self.plot_ui.plot_preview_fit = self.plot_ui.plot_preview_fit.wrapping_add(1);
                Task::none()
            }
            M::PreviewPlot => {
                self.plot_ui.plot_preview = None;
                self.active_modal = self.modal_behind_preview();
                self.on_plot_dlg_commit(false)
            }
            M::Commit if self.print_all.print_all_options => self.on_plot_dlg_commit_pressed(),
            M::Commit => self.on_plot_dlg_commit(false),
        }
    }

    fn on_plot_dlg_close(&mut self) -> Task<Message> {
        // Keep the user's last Plot choices available for the next
        // invocation even when the dialog was simply closed.
        self.save_config();
        self.close_active_modal();
        Task::none()
    }

    /// Put every option back to the driver's default.
    fn on_plot_dlg_printer_options_reset(&mut self) -> Task<Message> {
        if let Some(draft) = self.plot_ui.plot_dialog.printer_editor.as_mut() {
            if let Some(options) = &draft.options {
                draft.choices = options
                    .iter()
                    .map(|option| (option.key.clone(), option.default.clone()))
                    .collect();
            }
        }
        Task::none()
    }

    fn on_plot_dlg_paper(&mut self, s: String) -> Task<Message> {
        self.plot_ui.plot_dialog.paper = s;
        let (w, h) = plot_dialog_sheet_mm(&self.plot_ui.plot_dialog);
        self.plot_ui.plot_dialog.paper_width_mm = w;
        self.plot_ui.plot_dialog.paper_height_mm = h;
        Task::none()
    }

    fn on_plot_dlg_orientation(&mut self, s: String) -> Task<Message> {
        self.plot_ui.plot_dialog.orientation = s;
        let (w, h) = plot_dialog_sheet_mm(&self.plot_ui.plot_dialog);
        self.plot_ui.plot_dialog.paper_width_mm = w;
        self.plot_ui.plot_dialog.paper_height_mm = h;
        Task::none()
    }

    fn on_plot_dlg_scale(&mut self, s: String) -> Task<Message> {
        if self.plot_ui.plot_dialog.area != "Layout" {
            self.plot_ui.plot_dialog.scale = s;
            self.refresh_custom_scale_fields();
        }
        Task::none()
    }

    /// List only the user's own sheets in the paper size picker.
    fn on_plot_flag_only_custom_papers(&mut self) -> Task<Message> {
        let d = &mut self.plot_ui.plot_dialog;
        d.only_custom_papers = !d.only_custom_papers;
        // Saved at once, like the custom sheets themselves.
        self.save_config();
        Task::none()
    }

    fn on_plot_dlg_printer(&mut self, s: String) -> Task<Message> {
        // Driver choices belong to a printer; the editor closes when
        // the target changes.
        self.plot_ui.plot_dialog.printer_editor = None;
        self.plot_ui.plot_dialog.file_dwf = s == OUT_DWF;
        self.plot_ui.plot_dialog.file_image = s == OUT_IMAGE;
        if s == OUT_PDF || s == OUT_DWF || s == OUT_IMAGE {
            self.plot_ui.plot_dialog.to_file = true;
            self.plot_ui.plot_dialog.file_svg = false;
        } else if s == OUT_SVG {
            self.plot_ui.plot_dialog.to_file = true;
            self.plot_ui.plot_dialog.file_svg = true;
        } else if s == OUT_DEFAULT {
            self.plot_ui.plot_dialog.to_file = false;
            self.plot_ui.plot_dialog.file_svg = false;
            self.plot_ui.plot_dialog.printer = None;
        } else {
            self.plot_ui.plot_dialog.to_file = false;
            self.plot_ui.plot_dialog.file_svg = false;
            self.plot_ui.plot_dialog.printer = Some(s);
        }
        self.save_config();
        // This is an explicit device change, so PAPERUPDATE may
        // reconcile an unsupported sheet when its capabilities arrive.
        self.request_printer_media(true)
    }

    /// A printer answered (or failed) the media query started when it was
    /// selected; carries the printer's name so a stale answer for a printer
    /// the user has since left is ignored.
    fn on_plot_dlg_printer_media(
        &mut self,
        printer: String,
        caps: Option<std::sync::Arc<crate::output::plot_device::PrinterCapabilities>>,
    ) -> Task<Message> {
        let still_current = !self.plot_ui.plot_dialog.to_file
            && self.plot_ui.plot_dialog.printer.as_deref() == Some(printer.as_str());

        if still_current {
            self.plot_ui.plot_dialog.printer_media = caps;

            let reconcile = self
                .plot_ui.plot_reconcile_printer_media
                .as_deref()
                .is_some_and(|pending| pending.eq_ignore_ascii_case(&printer));

            if reconcile {
                // Keep the explicit-device context alive while this
                // printer remains selected. Capability updates for the
                // same user-selected device must continue to obey
                // PAPERUPDATE.
                self.reconcile_sheet_with_printer(&printer);
            }
        }

        Task::none()
    }

    /// The driver options of a printer arrived (or failed to), for the
    /// in-line properties editor; carries the printer's name so a late
    /// answer for a printer the user has since left is ignored.
    fn on_plot_dlg_printer_options_loaded(
        &mut self,
        printer: String,
        result: Result<Vec<crate::output::print_to_printer::PrinterOption>, String>,
    ) -> Task<Message> {
        let dialog = &mut self.plot_ui.plot_dialog;
        if let Some(draft) = dialog.printer_editor.as_mut() {
            if draft.printer == printer {
                match result {
                    Ok(options) => {
                        // Start from the remembered choices, then the
                        // driver's defaults.
                        let remembered = dialog
                            .driver_options
                            .get(&printer)
                            .cloned()
                            .unwrap_or_default();
                        draft.choices = options
                            .iter()
                            .map(|option| {
                                let choice = remembered
                                    .get(&option.key)
                                    .filter(|c| {
                                        option.choices.iter().any(|x| &x.keyword == *c)
                                    })
                                    .cloned()
                                    .unwrap_or_else(|| option.default.clone());
                                (option.key.clone(), choice)
                            })
                            .collect();
                        draft.options = Some(options);
                    }
                    Err(error) => draft.error = Some(error),
                }
            }
        }
        Task::none()
    }

    /// Keep the editor's choices for the printer and close it.
    fn on_plot_dlg_printer_options_apply(&mut self) -> Task<Message> {
        if let Some(draft) = self.plot_ui.plot_dialog.printer_editor.take() {
            let overrides = draft.overrides();
            if overrides.is_empty() {
                self.plot_ui.plot_dialog.driver_options.remove(&draft.printer);
            } else {
                self.plot_ui.plot_dialog
                    .driver_options
                    .insert(draft.printer.clone(), overrides);
            }
            self.save_config();
        }
        Task::none()
    }

    fn on_plot_dlg_area(&mut self, s: String) -> Task<Message> {
        if self.print_all.print_all_options && s != "Layout" {
            return Task::none();
        }
        // A paper Layout page setup commonly carries physical-sheet
        // origin and 1:1 scale. Those values are correct only for
        // Layout; carrying them into Window/Extents/Display moves a
        // large selected area off-page. Enter the common area modes
        // with centered, fit-to-paper defaults.
        if self.plot_ui.plot_dialog.area == "Layout" && s != "Layout" {
            self.normalize_common_plot_dialog();
        }
        if s == "Layout" && self.plot_ui.plot_dialog.area != "Layout" {
            self.plot_ui.plot_dialog.center = false;
            self.plot_ui.plot_dialog.offset_x = "0.0".into();
            self.plot_ui.plot_dialog.offset_y = "0.0".into();
            self.plot_ui.plot_dialog.fit_to_paper = false;
            self.plot_ui.plot_dialog.scale = scale_name_for_factor(&self.plot_ui.plot_dialog.scales, 1.0)
                .unwrap_or_else(|| "1:1".into());
        }
        self.plot_ui.plot_dialog.area = s;
        self.refresh_custom_scale_fields();
        Task::none()
    }

    /// The unit the page setup counts in (offsets, custom scale).
    fn on_plot_dlg_paper_units(&mut self, s: String) -> Task<Message> {
        use crate::io::paper_catalog::PaperUnits;
        let units = if s == "Inches" {
            PaperUnits::Inches
        } else {
            PaperUnits::Millimeters
        };
        let d = &mut self.plot_ui.plot_dialog;
        if units != d.paper_units {
            // The offsets are physical distances: re-spell them in the
            // new unit. The scale converts with the unit on its own.
            let convert = |text: &str| {
                d.paper_units
                    .read(text)
                    .map(|value| units.from_mm(d.paper_units.to_mm(value)))
                    .map(|value| trim_decimals(&format!("{value:.6}")))
                    .unwrap_or_else(|| text.to_string())
            };
            d.offset_x = convert(&d.offset_x);
            d.offset_y = convert(&d.offset_y);
            d.paper_units = units;
            self.refresh_custom_scale_fields();
        }
        Task::none()
    }

    fn on_plot_dlg_flag(&mut self, f: PlotFlag) -> Task<Message> {
        let d = &mut self.plot_ui.plot_dialog;
        match f {
            PlotFlag::Background => d.background = !d.background,
            PlotFlag::MergeLines => d.merge_lines = !d.merge_lines,
            PlotFlag::FitToPaper if d.area != "Layout" => {
                d.fit_to_paper = !d.fit_to_paper;
                if d.fit_to_paper {
                    d.scale_lw = false;
                }
            }
            PlotFlag::Center if d.area != "Layout" => d.center = !d.center,
            PlotFlag::ScaleLw if !d.fit_to_paper => d.scale_lw = !d.scale_lw,
            PlotFlag::PlotStyles if !d.style_name.is_empty() => {
                d.apply_plot_styles = !d.apply_plot_styles
            }
            PlotFlag::DisplayStyles if d.paper_space && !d.style_name.is_empty() => {
                d.show_plot_styles = !d.show_plot_styles
            }
            PlotFlag::UpsideDown => {
                d.upside_down = !d.upside_down;
            }
            PlotFlag::Lineweights => d.lineweights = !d.lineweights,
            PlotFlag::Transparency => d.transparency = !d.transparency,
            PlotFlag::PaperspaceLast if d.paper_space => {
                d.paperspace_last = !d.paperspace_last
            }
            PlotFlag::VectorEdges if d.paper_space => d.vector_edges = !d.vector_edges,
            PlotFlag::Stamp => d.stamp = !d.stamp,
            // SVG-only preference; hidden and inert for printer/PDF
            // output exactly like the SVG file-format gate checks.
            PlotFlag::NonScalingStroke if d.to_file && d.file_svg => {
                d.non_scaling_stroke = !d.non_scaling_stroke;
            }
            PlotFlag::HidePaperspace => d.hide_paperspace = !d.hide_paperspace,
            PlotFlag::SaveToLayout => d.save_to_layout = !d.save_to_layout,
            PlotFlag::OpenWhenDone => d.open_when_done = !d.open_when_done,
            PlotFlag::TextAsOutlines if d.to_file && d.file_svg => {
                d.text_as_outlines = !d.text_as_outlines;
            }
            PlotFlag::LayerAttributes if d.to_file && d.file_svg => {
                d.layer_attributes = !d.layer_attributes;
            }
            PlotFlag::PdfLayers => d.pdf_layers = !d.pdf_layers,
            PlotFlag::GeoPdf
                if (d.to_file || cfg!(target_arch = "wasm32"))
                    && (!(d.file_svg || d.file_dwf || d.file_image)
                        || cfg!(target_arch = "wasm32"))
                    && !d.paper_space
                    && d.area != "Layout" =>
            {
                d.geopdf = !d.geopdf;
            }
            _ => {}
        }
        Task::none()
    }

    fn on_plot_dlg_style(&mut self, name: String) -> Task<Message> {
        if name == STYLE_NONE {
            self.plot_style_panel.active_plot_style = None;
            self.plot_ui.plot_dialog.style_name.clear();
            self.plot_ui.plot_dialog.apply_plot_styles = false;
            self.plot_ui.plot_dialog.show_plot_styles = false;
            self.plot_ui.plot_dialog.style_missing = false;
            self.plot_ui.plot_dialog.style_error = None;
        } else {
            match self.load_layout_plot_style(&name) {
                Ok(table) => {
                    self.plot_ui.plot_dialog.style_name = table.name.clone();
                    self.plot_ui.plot_dialog.apply_plot_styles = true;
                    self.plot_ui.plot_dialog.style_missing = false;
                    self.plot_ui.plot_dialog.style_error = None;
                    self.report_plot_style_warnings(&table);
                    self.plot_style_panel.active_plot_style = Some(table);
                }
                Err(error) => {
                    self.plot_ui.plot_dialog.style_name = name;
                    self.plot_ui.plot_dialog.style_missing = true;
                    self.command_line.push_error(&error);
                    self.plot_ui.plot_dialog.style_error = Some(error);
                }
            }
        }
        Task::none()
    }

    fn on_plot_dlg_pick_window(&mut self) -> Task<Message> {
        if self.print_all.print_all_options {
            return Task::none();
        }
        let i = self.active_tab;
        if self.tabs[i].scene.session.current_layout != "Model"
            && self.tabs[i].scene.session.active_viewport.is_some()
        {
            // A layout Window is selected in paper coordinates and may
            // extend anywhere on the canvas, including outside the sheet.
            // Leave MSPACE so the floating viewport cannot constrain the
            // two picks to its model view.
            self.tabs[i].scene.session.deselect_all();
            self.tabs[i].scene.session.active_viewport = None;
            self.adopt_view_display(i);
            self.tabs[i].refresh_active_ucs();
            self.refresh_properties();
            self.sync_dyn_fields();
        }
        self.close_active_modal();
        if let Some(setup) = &mut self.plot_ui.setup_layouts {
            setup.pick_starts = true;
        }
        Task::done(Message::Command("PLOTWINDOW".into()))
    }

    /// Pick a named page setup (loads its values into the editor).
    fn on_plot_dlg_select_setup(&mut self, name: String) -> Task<Message> {
        // Leaving a row mid-rename commits it; otherwise the rename
        // field would follow the selection onto every clicked row.
        if self.plot_ui.plot_dialog.name_rename && self.plot_ui.plot_dialog.selected_setup != name {
            let _ = self.on_plot_dlg(M::NameCommit);
        }
        // Print All Options edits the page setups represented by the
        // layout rows. With "Save changes to layout" enabled, preserve
        // the setup we are leaving before another one is loaded.
        if self.print_all.print_all_options
            && self.plot_ui.plot_dialog.save_to_layout
            && self.plot_ui.plot_dialog.selected_setup != name
        {
            let previous = self.plot_ui.plot_dialog.selected_setup.clone();

            if is_layout_entry(&previous) {
                let layout = layout_entry_name(&previous).to_string();
                self.apply_dialog_to_named_layout(&layout);
            } else if previous == crate::ui::window::plot::SETUP_PREV {
                // `<previous>` is a transient snapshot, not an actual
                // page setup. `plot_prev_context` records which layout
                // that snapshot came from.
                //
                // If the user returns to that same layout, commit the
                // restored snapshot to it before reloading the row.
                if let Some((tab, layout)) = self.plot_ui.plot_prev_context.clone() {
                    let target = format!("*{layout}*");

                    if tab == self.active_tab && name == target {
                        self.apply_dialog_to_named_layout(&layout);
                    }
                }
            }
        }

        self.select_page_setup(&name);

        if self.print_all.print_all_options {
            self.plot_ui.plot_dialog.paper_space = true;
            self.plot_ui.plot_dialog.area = "Layout".into();
        }

        // The setup may name a different printer.
        self.request_printer_media(true)
    }

    /// Create a new named page setup from the current editor values.
    fn on_plot_dlg_new_setup(&mut self) -> Task<Message> {
        if self.print_all.print_all_options {
            return Task::none();
        }
        // Create a setup from the current editor values, then start an
        // inline rename so the user can name it.
        let name = self.next_page_setup_name("Setup");
        self.save_dialog_page_setup(&name);
        self.tabs[self.active_tab].dirty = true;
        self.plot_ui.plot_dialog.selected_setup = name.clone();
        self.refresh_page_setups();
        self.plot_ui.plot_dialog.name_input = Some(name);
        self.plot_ui.plot_dialog.name_rename = true;
        iced::widget::operation::focus(crate::ui::window::plot::setup_rename_id())
    }

    /// Duplicate the selected page setup.
    fn on_plot_dlg_copy_setup(&mut self) -> Task<Message> {
        if self.print_all.print_all_options {
            return Task::none();
        }
        // Duplicate the selected entry — a layout OR a named setup —
        // into a new standalone named page setup.
        let sel = self.plot_ui.plot_dialog.selected_setup.clone();
        let scene = &self.tabs[self.active_tab].scene;
        let (src_ps, base) = if is_layout_entry(&sel) {
            let ln = layout_entry_name(&sel);
            (scene.session.plot_settings_for(ln), format!("{ln} copy"))
        } else {
            (scene.page_setup_get(&sel), format!("{sel} copy"))
        };
        if let Some(ps) = src_ps {
            let name = self.next_page_setup_name(&base);
            self.tabs[self.active_tab].scene.page_setup_save(&name, ps);
            self.tabs[self.active_tab].dirty = true;
            self.plot_ui.plot_dialog.selected_setup = name.clone();
            self.refresh_page_setups();
            self.plot_ui.plot_dialog.name_input = Some(name);
            self.plot_ui.plot_dialog.name_rename = true;
            return iced::widget::operation::focus(
                crate::ui::window::plot::setup_rename_id(),
            );
        }
        Task::none()
    }

    /// Begin an inline rename of the given page setup row.
    fn on_plot_dlg_rename_start(&mut self, name: String) -> Task<Message> {
        if self.print_all.print_all_options {
            return Task::none();
        }
        // Only standalone named setups can be renamed.
        if is_layout_entry(&name) || is_special_entry(&name) {
            return Task::none();
        }
        self.plot_ui.plot_dialog.selected_setup = name.clone();
        if let Some(ps) = self.tabs[self.active_tab].scene.page_setup_get(&name) {
            self.load_plotsettings_into_dialog(&ps);
        }
        self.plot_ui.plot_dialog.name_input = Some(name);
        self.plot_ui.plot_dialog.name_rename = true;
        iced::widget::operation::focus(crate::ui::window::plot::setup_rename_id())
    }

    /// Delete the selected named page setup.
    fn on_plot_dlg_delete_setup(&mut self) -> Task<Message> {
        if self.print_all.print_all_options {
            return Task::none();
        }
        let sel = self.plot_ui.plot_dialog.selected_setup.clone();
        if !sel.is_empty() && !is_layout_entry(&sel) {
            self.tabs[self.active_tab].scene.page_setup_delete(&sel);
            self.tabs[self.active_tab].dirty = true;
            self.plot_ui.plot_dialog.selected_setup.clear();
            self.plot_ui.plot_dialog.name_input = None;
            self.plot_ui.plot_dialog.name_rename = false;
            self.refresh_page_setups();
        }
        Task::none()
    }

    /// Confirm the new/rename name.
    fn on_plot_dlg_name_commit(&mut self) -> Task<Message> {
        if let Some(name) = self.plot_ui.plot_dialog.name_input.take() {
            let name = name.trim().to_string();
            if !name.is_empty() {
                if self.plot_ui.plot_dialog.name_rename {
                    let old = self.plot_ui.plot_dialog.selected_setup.clone();
                    self.tabs[self.active_tab]
                        .scene
                        .page_setup_rename(&old, &name);
                } else {
                    self.save_dialog_page_setup(&name);
                }
                self.tabs[self.active_tab].dirty = true;
                self.plot_ui.plot_dialog.selected_setup = name;
                self.refresh_page_setups();
            }
        }
        self.plot_ui.plot_dialog.name_rename = false;
        Task::none()
    }

    fn on_plot_dlg_commit_pressed(&mut self) -> Task<Message> {
        self.plot_ui.plot_dialog.paper_space = true;
        self.plot_ui.plot_dialog.area = "Layout".into();
        self.sync_dialog_plot_runtime();
        self.save_config();
        self.print_all.print_all_settings_override = true;
        self.print_all.print_all_options = false;
        self.print_all.print_all_options_prev = None;
        self.print_all.print_all_plot_style_prev = None;
        self.print_all.print_all_plot_setup_prev = None;
        if let Some(previous) = self.print_all.print_all_plot_window_prev.take() {
            self.plot_ui.plot_window = previous;
        }
        self.refresh_print_all_setups();
        self.active_modal = Some(crate::app::ModalKind::PrintAll);
        self.reset_modal_geometry();
        Task::none()
    }

    pub(in crate::app) fn refresh_page_setups(&mut self) {
        use crate::ui::window::plot::{SETUP_NONE, SETUP_PREV};
        let scene = &self.tabs[self.active_tab].scene;
        // <none> / <previous>, then layouts (`*name*`), then named setups.
        let mut list = vec![SETUP_NONE.to_string(), SETUP_PREV.to_string()];
        list.extend(scene.layout_names().into_iter().map(|n| format!("*{n}*")));
        list.extend(scene.page_setup_names());
        self.plot_ui.plot_dialog.page_setups = list;
    }

    /// Apply a page-setup list selection to the editor. Handles the pseudo
    /// entries (`<none>` / `<previous>`), layout rows (`*name*`) and named
    /// setups.
    pub(in crate::app) fn select_page_setup(&mut self, name: &str) {
        use crate::ui::window::plot::{SETUP_NONE, SETUP_PREV};
        self.plot_ui.plot_dialog.selected_setup = name.to_string();
        if name == SETUP_NONE {
            self.plot_ui.plot_setup_template = None;
            // No page setup: default geometry + PDF output.
            let is_model = self.tabs[self.active_tab].scene.session.current_layout == "Model";
            let d = &mut self.plot_ui.plot_dialog;
            d.to_file = true;
            d.file_svg = false;
            d.file_dwf = false;
            d.file_image = false;
            let a4 = crate::io::paper_catalog::default_paper();
            d.paper = a4.canonical.to_string();
            d.orientation = "Landscape".into();
            (d.paper_width_mm, d.paper_height_mm) =
                a4.sheet_mm(crate::io::paper_catalog::Orientation::Landscape);
            d.area = if is_model {
                "Window".into()
            } else {
                "Layout".into()
            };
            d.center = true;
            d.offset_x = "0.0".into();
            d.offset_y = "0.0".into();
            d.paper_units = crate::io::paper_catalog::PaperUnits::Millimeters;
            d.upside_down = false;
            d.hide_paperspace = false;
            d.fit_to_paper = is_model;
            d.scale_lw = false;
            d.scale = scale_name_for_factor(&d.scales, 1.0)
                .or_else(|| d.scales.first().map(|(name, _)| name.clone()))
                .unwrap_or_else(|| "1:1".into());
            self.refresh_custom_scale_fields();
        } else if name == SETUP_PREV {
            if let Some(prev) = self.plot_ui.plot_prev.clone() {
                self.plot_ui.plot_dialog.copy_settings_from(&prev);
            }
        } else if is_layout_entry(name) {
            if let Some(ps) = self.tabs[self.active_tab]
                .scene
                .session.plot_settings_for(layout_entry_name(name))
            {
                self.load_plotsettings_into_dialog(&ps);
            }
        } else if let Some(ps) = self.tabs[self.active_tab].scene.page_setup_get(name) {
            self.load_plotsettings_into_dialog(&ps);
        }
    }

    /// A page-setup name based on `base` that isn't already taken (`base`,
    /// `base 2`, `base 3`, …).
    pub(in crate::app) fn next_page_setup_name(&self, base: &str) -> String {
        let existing = self.tabs[self.active_tab].scene.page_setup_names();
        if !existing.iter().any(|n| n == base) {
            return base.to_string();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|c| !existing.iter().any(|n| n == c))
            .unwrap_or_else(|| base.to_string())
    }

    /// Build a `PlotSettings` from the current dialog fields (for saving a named
    /// page setup).
    /// The dialog's values as a named page setup.
    pub(in crate::app) fn dialog_to_plotsettings(&self) -> document::objects::PlotSettings {
        self.plot_settings_from_dialog(self.dialog_base_settings())
    }

    /// Store the dialog's values as the named page setup `name`.
    pub(in crate::app) fn save_dialog_page_setup(&mut self, name: &str) {
        let ps = self.dialog_to_plotsettings();
        let transparency = self.plot_ui.plot_dialog.transparency;
        let scene = &mut self.tabs[self.active_tab].scene;
        scene.page_setup_save(name, ps);
        scene.set_page_setup_transparency(name, transparency);
    }

    /// Load a `PlotSettings` into the dialog editor fields.
    pub(in crate::app) fn load_plotsettings_into_dialog(
        &mut self,
        ps: &document::objects::PlotSettings,
    ) {
        use crate::io::paper_catalog::PaperUnits;
        use document::objects::{PlotType, ShadePlotMode};
        self.plot_ui.plot_setup_template = Some(ps.clone());
        if matches!(ps.plot_type, PlotType::Window) && !ps.plot_window.is_empty() {
            self.plot_ui.plot_window = Some((
                ps.plot_window.lower_left_x,
                ps.plot_window.lower_left_y,
                ps.plot_window.upper_right_x,
                ps.plot_window.upper_right_y,
            ));
            self.plot_ui.plot_dialog.window = self.plot_ui.plot_window;
        }
        let mut style_error = None;
        if !ps.current_style_sheet.is_empty() {
            match self.load_layout_plot_style(&ps.current_style_sheet) {
                Ok(table) => {
                    self.report_plot_style_warnings(&table);
                    self.plot_style_panel.active_plot_style = Some(table);
                }
                Err(error) => {
                    self.plot_style_panel.active_plot_style = None;
                    style_error = Some(error);
                }
            }
        }
        let active_style_name = self
            .plot_style_panel.active_plot_style
            .as_ref()
            .map(|table| table.name.clone());
        let style_name = if ps.current_style_sheet.is_empty() {
            String::new()
        } else if active_style_name
            .as_deref()
            .is_some_and(|name| name.eq_ignore_ascii_case(&ps.current_style_sheet))
        {
            active_style_name.clone().unwrap_or_default()
        } else {
            ps.current_style_sheet.clone()
        };
        let style_loaded = !style_name.is_empty()
            && active_style_name
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(&style_name));
        // The stored media name wins (it is what the source application wrote); a drawing
        // without a usable name is matched by size, and an unknown size keeps
        // its own dimensions as a custom sheet. The sheet's orientation is the
        // stored width/height order; the rotation below may flip it again.
        let paper =
            crate::io::paper_catalog::from_drawing(&ps.paper_size, ps.paper_width, ps.paper_height);
        let orient = if ps.paper_width >= ps.paper_height {
            "Landscape"
        } else {
            "Portrait"
        }
        .to_string();
        let family_unit_mm = self.tabs[self.active_tab].scene.scale_family_unit_mm();
        let transparency = crate::scene::plot_transparency(
            &self.tabs[self.active_tab].scene.session.document,
            ps.handle,
        );
        let d = &mut self.plot_ui.plot_dialog;
        d.transparency = transparency;
        d.paper = paper.canonical.to_string();
        d.paper_width_mm = ps.paper_width.max(1.0);
        d.paper_height_mm = ps.paper_height.max(1.0);
        d.orientation = orient;
        d.area = match ps.plot_type {
            PlotType::Window => "Window".to_string(),
            PlotType::Layout => "Layout".to_string(),
            PlotType::LastScreenDisplay => "Display".to_string(),
            PlotType::Limits => "Limits".to_string(),
            PlotType::View if !ps.plot_view_name.is_empty() => {
                d.plot_views.push(ps.plot_view_name.clone());
                d.plot_views.sort();
                d.plot_views.dedup();
                format!("View: {}", ps.plot_view_name)
            }
            _ => "Extents".to_string(),
        };
        if !d.paper_space && d.area == "Layout" {
            d.area = "Extents".into();
        }
        d.center = ps.flags.plot_centered;
        d.paper_units = match ps.paper_units {
            document::objects::PlotPaperUnits::Inches => PaperUnits::Inches,
            _ => PaperUnits::Millimeters,
        };
        let format_offset = |origin_mm| {
            let offset = d.paper_units.from_mm(origin_mm);
            if d.area == "Layout" {
                offset.to_string()
            } else {
                trim_decimals(&format!("{offset:.4}"))
            }
        };
        d.offset_x = format_offset(ps.origin_x);
        d.offset_y = format_offset(ps.origin_y);
        d.hide_paperspace = ps.flags.plot_hidden;
        let deg = ps.rotation.to_degrees() as i32;
        if matches!(deg, 90 | 270) {
            d.orientation = if d.orientation == "Portrait" {
                "Landscape"
            } else {
                "Portrait"
            }
            .into();
        }
        d.upside_down = matches!(deg, 180 | 270);
        d.fit_to_paper = d.area != "Layout" && ps.is_scale_to_fit();
        Self::load_plot_scale(d, ps, family_unit_mm);
        d.scale_lw = ps.flags.scale_lineweights && !d.fit_to_paper;
        d.lineweights = ps.flags.print_lineweights;
        d.paperspace_last = ps.flags.draw_viewports_first;
        d.shade = if ps.flags.plot_hidden {
            "Hidden Line"
        } else {
            match ps.shade_plot_mode {
                ShadePlotMode::Wireframe => "2D Wireframe",
                ShadePlotMode::Hidden => "Hidden Line",
                ShadePlotMode::Rendered => "Gouraud Shaded",
                ShadePlotMode::AsDisplayed => "As displayed",
            }
        }
        .into();
        d.quality = shade_quality_name(ps.shade_plot_resolution).into();
        Self::load_plot_device(d, ps);
        d.style_name = style_name;
        d.apply_plot_styles = ps.flags.plot_plot_styles;
        d.show_plot_styles = ps.flags.show_plot_styles;
        d.style_missing = !d.style_name.is_empty() && !style_loaded;
        d.style_error = if d.style_missing { style_error } else { None };
        self.refresh_custom_scale_fields();
    }

    /// The output device of stored plot settings: a file format or a printer.
    fn load_plot_device(
        d: &mut crate::ui::window::plot::PlotDialogState,
        ps: &document::objects::PlotSettings,
    ) {
        match crate::output::plot_device::PlotDevice::from_stored_name(&ps.printer_name).0 {
            crate::output::plot_device::PlotDevice::Pdf => {
                d.to_file = true;
                d.file_svg = false;
                // ponytail: DWF has no PlotDevice of its own; the stored
                // DWF6 name is recognised here and kept by the stored-name rule.
                d.file_dwf = crate::output::plot_device::is_dwf_device(&ps.printer_name);
                d.file_image = crate::output::plot_device::is_image_device(&ps.printer_name);
                d.printer = None;
            }
            crate::output::plot_device::PlotDevice::Printer(name) => {
                d.to_file = false;
                d.file_svg = false;
                d.file_dwf = false;
                d.file_image = false;
                d.printer = Some(name);
            }
            crate::output::plot_device::PlotDevice::None => {
                d.to_file = false;
                d.file_svg = false;
                d.file_dwf = false;
                d.file_image = false;
                d.printer = None;
            }
        }
    }

    /// The scale of stored plot settings as the name of an entry of the picker.
    fn load_plot_scale(
        d: &mut crate::ui::window::plot::PlotDialogState,
        ps: &document::objects::PlotSettings,
        family_unit_mm: f64,
    ) {
        let ratio = ps.scale_numerator / ps.scale_denominator;
        let stored_factor = if ratio.is_finite() && ratio > 0.0 {
            ratio
        } else if ps.flags.use_standard_scale
            && ps.standard_scale_factor.is_finite()
            && ps.standard_scale_factor > 0.0
        {
            ratio_from_stored_scale_factor(ps.standard_scale_factor, ps.paper_units)
        } else {
            ps.scale_type.scale_factor()
        };
        // The file's factor is per the layout's paper unit; the picker's are
        // per the drawing's scale-family unit (see `plot_settings_from_dialog`).
        // A Layout plot is always 1:1 paper, whatever the family unit: a
        // metre drawing showed it as 1:1000 (#2219).
        let target_factor = if d.area == "Layout" {
            1.0
        } else if stored_factor.is_finite() && stored_factor > 0.0 {
            stored_factor * plot_paper_unit_mm(ps.paper_units) / family_unit_mm
        } else {
            1.0
        };
        if !d.fit_to_paper {
            // Layout plots are 1:1 in paper units irrespective of INSUNITS.
            // A legacy metre DWG can have a physical viewport "1:1" scale
            // (1000 mm/model unit) next to an imperial 1:1 scale object.
            // Prefer the explicit paper ratio label over an unrelated
            // architectural name that merely happens to have factor 1.
            d.scale = if d.area == "Layout" && d.scales.iter().any(|(name, _)| name == "1:1") {
                "1:1".to_string()
            } else {
                // A scale the drawing has no name for stays what it is.
                scale_name_for_factor(&d.scales, target_factor)
                    .unwrap_or_else(|| custom_scale_entry(&mut d.scales, target_factor))
            };
        } else if !d.scales.iter().any(|(name, _)| name == &d.scale) {
            // A fitted plot's stored ratio is what the fit computed, not a
            // choice; the picker just needs a valid entry behind it.
            d.scale = scale_name_for_factor(&d.scales, 1.0)
                .or_else(|| d.scales.first().map(|(name, _)| name.clone()))
                .unwrap_or_else(|| "1:1".into());
        }
    }

    /// Tell the user what a plot style table's loader had to tolerate.
    pub(in crate::app) fn report_plot_style_warnings(
        &mut self,
        table: &crate::io::plot_style::PlotStyleTable,
    ) {
        for warning in &table.load_warnings {
            let name = &table.name;
            self.command_line
                .push_warning(&format!("{name}: {warning}"));
        }
    }

    /// Copy transient paper/scale choices out of the dialog without changing
    /// the active layout.
    pub(in crate::app) fn sync_dialog_plot_runtime(&mut self) {
        let d = &self.plot_ui.plot_dialog;
        self.plot_ui.plot_paper = plot_dialog_paper(d);
        self.plot_ui.plot_orientation = plot_dialog_orientation(d);
    }

    pub(in crate::app) fn apply_dialog_to_layout(&mut self) {
        self.sync_dialog_plot_runtime();
        self.apply_plot_page_settings();
        let layout = self.tabs[self.active_tab].scene.session.current_layout.clone();
        self.note_page_setup_written(&layout);
    }

    fn stored_page_setup(&self, layout: &str) -> Option<document::objects::PlotSettings> {
        self.tabs[self.active_tab].scene.session.plot_settings_for(layout)
    }

    /// The dialog wrote the page setup of `layout` itself, so what it shows is
    /// still that layout's.
    pub(super) fn note_page_setup_written(&mut self, layout: &str) {
        let shown = self
            .plot_ui.plot_prev_context
            .as_ref()
            .is_some_and(|(tab, name)| *tab == self.active_tab && name == layout);
        if shown {
            self.plot_ui.plot_context_setup = self.stored_page_setup(layout);
        }
    }

    /// Persist the current Plot editor into a specific layout.
    ///
    /// This is needed by Print All Options because selecting `*Layout1*`,
    /// `*Layout2*`, etc. does not switch `scene.session.current_layout`.
    pub(in crate::app) fn apply_dialog_to_named_layout(&mut self, layout_name: &str) {
        use document::objects::{PlotPaperUnits, PlotSettings};

        let i = self.active_tab;

        let base = self.tabs[i]
            .scene
            .session.plot_settings_for(layout_name)
            .unwrap_or_else(|| {
                let mut settings = PlotSettings::new("");
                settings.paper_units = PlotPaperUnits::Millimeters;
                settings
            });

        let ps = self.plot_settings_from_dialog(base);

        if self.tabs[i]
            .scene
            .set_layout_plot_settings(layout_name, &ps)
        {
            let transparency = self.plot_ui.plot_dialog.transparency;
            self.tabs[i]
                .scene
                .set_layout_plot_transparency(layout_name, transparency);
            self.tabs[i].dirty = true;
            self.note_page_setup_written(layout_name);
            // A page set on a never-opened layout opens it, as PAGESETUP does.
            if self.tabs[i].scene.layout_setup.unopened_layouts.remove(layout_name) {
                self.tabs[i].scene.initialize_layout_default_viewport(layout_name);
            }

            if self.tabs[i].scene.session.current_layout == layout_name {
                self.tabs[i].scene.bump_geometry_no_blocks();
            }
        }
    }

    /// Open a preview PDF, export a PDF, or send the job to the chosen printer.
    pub(in crate::app) fn on_plot_dlg_commit(&mut self, preview: bool) -> Task<Message> {
        let d = self.plot_ui.plot_dialog.clone();
        // The web dialog only offers PDF output, but a page setup loaded from
        // the drawing can still seed `to_file = false` — always export there.
        #[cfg(target_arch = "wasm32")]
        let to_file = true;
        #[cfg(not(target_arch = "wasm32"))]
        let to_file = d.to_file;
        if d.style_missing && d.apply_plot_styles {
            // The plot goes on without a table (`dialog_plot_style` is None).
            self.warn_plot_style_missing(std::slice::from_ref(&d.style_name));
        }
        if d.geopdf
            && !preview
            && to_file
            && (!(d.file_svg || d.file_dwf || d.file_image) || cfg!(target_arch = "wasm32"))
            && d.area != "Layout"
        {
            // Missing CRS or units means the ordinary plain-PDF fallback; only
            // malformed geospatial state or an unsupported frame fails here.
            if let Err(error) = self.geopdf_eligibility() {
                self.command_line.push_error(&error);
                return Task::none();
            }
        }
        // Remember the user's print preferences across sessions.
        self.save_config();
        // A preview never touches the layout; a sent plot writes the dialog
        // into it when "Save changes to layout" is on, so the page setup
        // remembers the last plot the way other applications expect. The
        // runtime paper/scale choices drive this one plot operation either way.
        if !preview && d.save_to_layout {
            self.apply_page_setup_window();
        } else {
            self.sync_dialog_plot_runtime();
        }
        self.active_modal = None;
        self.reset_modal_geometry();
        if preview {
            self.settle_for_plot();
        } else {
            self.before_plot();
        }

        // Extents, Window and Display use one plot path in both spaces. Only
        // Paper-space Layout is special: it uses the physical sheet bounds.
        if d.area != "Layout" {
            let job = match d.area.as_str() {
                "Display" => self.display_plot_job(),
                "Extents" => self.extents_plot_job(),
                "Limits" => self.limits_plot_job(),
                "Window" => self.window_plot_job(),
                area if area.starts_with("View: ") => {
                    self.named_view_plot_job(area.trim_start_matches("View: "))
                }
                _ => None,
            };
            let Some(page) = job else {
                self.command_line
                    .push_error(crate::t!("Plot area is empty. Pick a larger window.").as_ref());
                self.active_modal = self.modal_behind_preview();
                return Task::none();
            };
            if !preview
                && to_file
                && (!(d.file_svg || d.file_dwf || d.file_image) || cfg!(target_arch = "wasm32"))
            {
                if let Err(error) = self.validate_geopdf_page(&page) {
                    self.command_line.push_error(&error);
                    self.active_modal = Some(crate::app::ModalKind::Plot);
                    return Task::none();
                }
            }
            // Preview renders to a temp PDF and opens it — never a save dialog,
            // whatever the output target is.
            if preview {
                let stem = self.active_stem("");
                let work = move || {
                    crate::output::print_to_printer::preview_page_pdf(&stem, &page)
                        .map(|_| crate::t!("Opened plot preview.").into_owned())
                        .map_err(|e| crate::tf!("Preview failed: {e}").into_owned())
                };
                return self.run_plot_work(d.background, true, work);
            }
            if to_file {
                // Tested clipped export (opens a save dialog).
                return Task::done(Message::Plot(PlotMsg::WindowExport));
            }
            let tmp = crate::output::print_to_printer::temp_pdf_path("print");
            let opts = self.plot_print_options(&d);
            let work = move || {
                crate::output::pdf_export::export_pdf(&page, &tmp)
                    .and_then(|_| crate::output::print_to_printer::print_existing_pdf(&tmp, &opts))
                    .map(|printer| crate::tf!("Sent to printer: {printer}").into_owned())
                    .map_err(|e| crate::tf!("Print failed: {e}").into_owned())
            };
            return self.run_plot_work(true, false, work);
        }

        let page = self.layout_plot_page();

        if preview {
            let stem = self.active_stem("");
            let work = move || {
                crate::output::print_to_printer::preview_page_pdf(&stem, &page)
                    .map(|_| crate::t!("Opened plot preview.").into_owned())
                    .map_err(|e| crate::tf!("Preview failed: {e}").into_owned())
            };
            return self.run_plot_work(d.background, true, work);
        }

        if to_file {
            // Reuse the tested PDF export flow (it opens a save dialog).
            return Task::done(if d.file_dwf && cfg!(not(target_arch = "wasm32")) {
                Message::Plot(PlotMsg::ExportDwf)
            } else {
                Message::Plot(PlotMsg::Export)
            });
        }

        let opts = self.plot_print_options(&d);
        self.command_line
            .push_info(crate::t!("Sending to system printer…").as_ref());
        let work = move || {
            iced::futures::executor::block_on(crate::output::print_to_printer::print_wires_with(
                page, opts,
            ))
            .map(|printer| crate::tf!("Sent to printer: {printer}").into_owned())
            .map_err(|error| crate::tf!("Print failed: {error}").into_owned())
        };
        self.run_plot_work(true, false, work)
    }
}
