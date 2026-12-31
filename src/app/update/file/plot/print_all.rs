//! Plotting several layouts: the window that lists them, their page setups and their pages.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn on_print_all_open(&mut self) -> Task<Message> {
        let scene = &self.tabs[self.active_tab].scene;
        let layouts: Vec<String> = scene
            .layout_names()
            .into_iter()
            .filter(|name| name != "Model")
            .collect();
        // An empty layout, such as the one every new drawing starts with,
        // would be a blank page: it is on the list, not picked.
        let filled = scene.layouts_with_content();
        let any_filled = layouts.iter().any(|name| filled.contains(name));
        self.print_all.print_all_layouts = layouts
            .into_iter()
            .map(|name| {
                let picked = !any_filled || filled.contains(&name);
                (name, picked)
            })
            .collect();
        self.print_all.print_all_settings_override = false;
        // Each opening starts from the layouts' own page setups.
        self.print_all.print_all_setups.clear();
        self.print_all.print_all_landscape.clear();
        self.refresh_print_all_setups();
        self.active_modal = Some(crate::app::ModalKind::PrintAll);
        self.reset_modal_geometry();
        Task::none()
    }

    /// Set the Print All dialog's choices aside for an output that names its
    /// own layouts, each plotted with its own page setup.
    pub(super) fn take_print_all_choices(&mut self) -> SavedPrintAllChoices {
        SavedPrintAllChoices {
            layouts: std::mem::take(&mut self.print_all.print_all_layouts),
            setups: std::mem::take(&mut self.print_all.print_all_setups),
            landscape: std::mem::take(&mut self.print_all.print_all_landscape),
            save_to_layouts: std::mem::replace(&mut self.print_all.print_all_save_to_layouts, false),
        }
    }

    pub(super) fn restore_print_all_choices(&mut self, saved: SavedPrintAllChoices) {
        self.print_all.print_all_layouts = saved.layouts;
        self.print_all.print_all_setups = saved.setups;
        self.print_all.print_all_landscape = saved.landscape;
        self.print_all.print_all_save_to_layouts = saved.save_to_layouts;
    }

    /// Read again the drawing's named page setups and what each layout and
    /// each named setup prints on. A choice naming a setup that is gone falls
    /// back to the layout's own page setup.
    pub(in crate::app) fn refresh_print_all_setups(&mut self) {
        use crate::io::paper_catalog;
        use crate::ui::window::print_all::{OwnSheet, SetupChoice};
        let scene = &self.tabs[self.active_tab].scene;
        let names = scene.page_setup_names();
        let setup_sheets = names
            .iter()
            .filter_map(|name| {
                let setup = scene.page_setup_get(name)?;
                Some((name.clone(), page_setup_sheet_label(&setup)))
            })
            .collect();
        let layout_sheets = self
            .print_all
            .print_all_layouts
            .iter()
            .filter_map(|(name, _)| {
                let setup = scene.session.plot_settings_for(name)?;
                Some((name.clone(), page_setup_sheet_label(&setup)))
            })
            .collect();
        let own_sheets = self
            .print_all
            .print_all_layouts
            .iter()
            .filter_map(|(name, _)| {
                let setup = scene.session.plot_settings_for(name)?;
                let sheet = OwnSheet {
                    paper: paper_catalog::from_drawing(
                        &setup.paper_size,
                        setup.paper_width,
                        setup.paper_height,
                    )
                    .canonical
                    .into_owned(),
                    size_mm: page_setup_sheet_mm(&setup),
                    fit: fits_its_area(&setup),
                };
                Some((name.clone(), sheet))
            })
            .collect();
        let customs: Vec<_> = self
            .plot_ui
            .plot_dialog
            .custom_papers
            .iter()
            .map(|custom| custom.paper())
            .collect();
        let (papers, _) = paper_catalog::picker_list(
            paper_catalog::catalog().to_vec(),
            &customs,
            paper_catalog::default_paper(),
        );
        self.print_all.print_all_choices = std::iter::once(SetupChoice::Own)
            .chain(names.iter().cloned().map(SetupChoice::Named))
            .chain(papers.into_iter().map(|paper| SetupChoice::Paper(paper.canonical.into_owned())))
            .collect();
        self.print_all.print_all_own_sheets = own_sheets;
        self.print_all.print_all_setups.retain(|_, setup| match setup {
            SetupChoice::Named(setup) => names.contains(setup),
            _ => true,
        });
        self.print_all.print_all_setup_names = names;
        self.print_all.print_all_setup_sheets = setup_sheets;
        self.print_all.print_all_layout_sheets = layout_sheets;
    }

    /// Write the page setups and papers chosen in Print All into the selected
    /// layouts, the way Set Current of the Plot dialog writes one into the
    /// current layout.
    pub(in crate::app) fn save_print_all_setups_to_layouts(&mut self) -> Result<(), String> {
        use crate::ui::window::print_all::SetupChoice;
        let assignments: Vec<(String, SetupChoice)> = self
            .print_all
            .print_all_layouts
            .iter()
            .filter(|(_, on)| *on)
            .filter_map(|(layout, _)| {
                let choice = self.print_all.setup_choice(layout);
                let own = choice == SetupChoice::Own && self.print_all.page(layout).is_none();
                (!own).then(|| (layout.clone(), choice))
            })
            .collect();
        if assignments.is_empty() {
            return Ok(());
        }
        // One undo step takes the layouts back to their page setups.
        self.push_undo_snapshot(self.active_tab, "PAGESETUP");
        for (layout, choice) in &assignments {
            match choice {
                SetupChoice::Named(setup) => self.assign_page_setup_to_layout(layout, setup)?,
                _ => self.assign_paper_to_layout(layout)?,
            }
        }
        // The layouts now hold the setups: they are their own again.
        for (layout, _) in &assignments {
            self.print_all.print_all_setups.remove(layout);
            self.print_all.print_all_landscape.remove(layout);
        }
        self.refresh_print_all_setups();
        Ok(())
    }

    /// The page setup of `layout` on the paper chosen for it in Print All,
    /// `None` when no paper is.
    fn page_setup_on_paper(&mut self, layout: &str) -> Result<Option<SheetSetup>, String> {
        use crate::ui::window::print_all::{paper_mm, sheet_ratio};
        let Some((paper, landscape)) = self.print_all.page(layout) else {
            return Ok(None);
        };
        let own = self.tabs[self.active_tab]
            .scene
            .session
            .plot_settings_for(layout)
            .ok_or_else(|| {
                let name = layout;
                crate::tf!("Layout '{name}' has no page setup.").into_owned()
            })?;
        let size = paper_mm(&paper, landscape);

        // The Plot dialog knows the media name, the margins and the rotation
        // a paper is stored with. The plot style has no part in it, and its
        // table is not looked for here.
        let original_dialog = self.plot_ui.plot_dialog.clone();
        let original_window = self.plot_ui.plot_window;
        let original_setup = self.plot_ui.plot_setup_template.clone();
        let mut plain = own.clone();
        plain.current_style_sheet.clear();
        self.plot_ui.plot_dialog.paper_space = true;
        self.load_plotsettings_into_dialog(&plain);
        let d = &mut self.plot_ui.plot_dialog;
        d.paper = paper.canonical.to_string();
        d.orientation = if landscape { "Landscape" } else { "Portrait" }.into();
        (d.paper_width_mm, d.paper_height_mm) = size;
        let on_paper = self.plot_settings_from_dialog(plain);
        self.plot_ui.plot_dialog = original_dialog;
        self.plot_ui.plot_window = original_window;
        self.plot_ui.plot_setup_template = original_setup;

        let mut settings = own.clone();
        settings.paper_size = on_paper.paper_size;
        settings.paper_width = on_paper.paper_width;
        settings.paper_height = on_paper.paper_height;
        settings.margins = on_paper.margins;
        settings.rotation = on_paper.rotation;
        let mut ratio = 1.0;
        if !fits_its_area(&own) {
            ratio = sheet_ratio(page_setup_sheet_mm(&own), size);
        }
        if (ratio - 1.0).abs() > 1e-9 {
            let (num, den) = (own.scale_numerator, own.scale_denominator);
            let (num, den) = if !own.is_scale_to_fit() && num > 0.0 && den > 0.0 { (num, den) } else { (1.0, 1.0) };
            // Written the way it reads: 1:2, not 0.5:1.
            let (num, den) = if ratio < 1.0 { (num, den / ratio) } else { (num * ratio, den) };
            settings.set_custom_scale(num, den);
            settings.flags.use_standard_scale = false;
            settings.standard_scale_factor = num / den;
            // The offset is a distance on the paper.
            settings.origin_x *= ratio;
            settings.origin_y *= ratio;
        }
        Ok(Some(SheetSetup { settings, sheet_ratio: Some(ratio) }))
    }

    /// Write the paper chosen for `layout` in Print All into the layout. Its
    /// drawing stays in the middle of the new sheet.
    fn assign_paper_to_layout(&mut self, layout: &str) -> Result<(), String> {
        let Some(SheetSetup { mut settings, .. }) = self.page_setup_on_paper(layout)? else {
            return Ok(());
        };
        let i = self.active_tab;
        let scene = &mut self.tabs[i].scene;
        let sheet = |scene: &crate::scene::Scene| {
            scene.session.document.objects.values().find_map(|object| match object {
                document::objects::ObjectType::Layout(l) if l.name == layout => {
                    let ((x0, y0), (x1, y1)) = crate::scene::Scene::layout_sheet(l)?;
                    let unit = crate::scene::Scene::layout_unit_factor(l);
                    Some(((x0 + x1) / 2.0, (y0 + y1) / 2.0, unit))
                }
                _ => None,
            })
        };
        let before = sheet(scene);
        scene.set_layout_plot_settings(layout, &settings);
        if settings.plot_type == document::objects::PlotType::Layout {
            if let (Some((x0, y0, _)), Some((x1, y1, unit))) = (before, sheet(scene)) {
                // The sheet starts the plot offset before its origin.
                settings.origin_x += (x1 - x0) / unit;
                settings.origin_y += (y1 - y0) / unit;
                scene.set_layout_plot_settings(layout, &settings);
            }
        }
        // A page set on a never-opened layout opens it, as PAGESETUP does.
        if scene.layout_setup.unopened_layouts.remove(layout) {
            scene.initialize_layout_default_viewport(layout);
        }
        scene.bump_geometry_no_blocks();
        self.tabs[i].dirty = true;
        self.note_page_setup_written(layout);
        Ok(())
    }

    /// Make the named page setup `setup` the page setup of `layout`.
    pub(in crate::app) fn assign_page_setup_to_layout(
        &mut self,
        layout: &str,
        setup: &str,
    ) -> Result<(), String> {
        let i = self.active_tab;
        let settings = self.tabs[i].scene.page_setup_get(setup).ok_or_else(|| {
            let name = setup;
            crate::tf!("the drawing has no page setup named '{name}'.").into_owned()
        })?;
        let original_layout = self.tabs[i].scene.session.current_layout.clone();
        let original_viewport = self.tabs[i].scene.session.active_viewport;
        let original_dialog = self.plot_ui.plot_dialog.clone();
        let original_style = self.plot_style_panel.active_plot_style.clone();
        let original_window = self.plot_ui.plot_window;
        let original_setup = self.plot_ui.plot_setup_template.clone();
        let original_camera = self.tabs[i].scene.view_state.camera.borrow().clone();
        let original_camera_generation = self.tabs[i].scene.epochs.camera_generation;

        let scene = &mut self.tabs[i].scene;
        scene.session.current_layout = layout.to_string();
        scene.session.active_viewport = None;
        scene.load_current_layout_state();
        // A page set on a never-opened layout opens it, as PAGESETUP does.
        if scene.layout_setup.unopened_layouts.remove(layout) {
            scene.initialize_layout_default_viewport(layout);
        }
        self.plot_ui.plot_dialog.paper_space = true;
        self.plot_ui.plot_window = None;
        self.plot_ui.plot_dialog.window = None;
        self.load_plotsettings_into_dialog(&settings);
        self.apply_dialog_to_layout();

        self.tabs[i].scene.session.current_layout = original_layout;
        self.tabs[i].scene.session.active_viewport = original_viewport;
        self.tabs[i].scene.load_current_layout_state();
        self.plot_ui.plot_dialog = original_dialog;
        self.plot_style_panel.active_plot_style = original_style;
        self.plot_ui.plot_window = original_window;
        self.plot_ui.plot_setup_template = original_setup;
        *self.tabs[i].scene.view_state.camera.borrow_mut() = original_camera;
        self.tabs[i].scene.epochs.camera_generation = original_camera_generation;
        self.tabs[i].scene.bump_geometry_no_blocks();
        Ok(())
    }

    pub(in crate::app) fn on_print_all_options(&mut self) -> Task<Message> {
        let previous = self.plot_ui.plot_dialog.clone();
        let previous_style = self.plot_style_panel.active_plot_style.clone();
        let previous_window = self.plot_ui.plot_window;

        // Refresh runtime-only data such as printers, available media,
        // CTB names, scales and page-setup rows.
        //
        // `on_plot_dialog_open()` also seeds the editor from the active
        // layout. That is correct for normal PLOT, but Print All Options is a
        // shared batch override editor: its persisted user choices must win.
        let task = self.on_plot_dialog_open();

        // Restore only user-editable values. `copy_settings_from` deliberately
        // leaves the freshly refreshed runtime lists intact.
        //
        // Do this even on the first Print All Options opening after restarting
        // OCS. Previously this happened only when `print_all_settings_override`
        // was already true, so the first opening always fell back to the
        // active layout/default A4 and lost the persisted CTB selection.
        self.plot_ui.plot_dialog.copy_settings_from(&previous);

        // Preserve the parsed CTB when it matches the restored selection.
        // If it is absent/stale, dialog_plot_style() can resolve it by name.
        self.plot_style_panel.active_plot_style = previous_style.clone();
        self.plot_ui.plot_window = previous_window;

        self.print_all.print_all_options_prev = Some(previous);
        self.print_all.print_all_plot_style_prev = Some(previous_style);
        self.print_all.print_all_plot_window_prev = Some(previous_window);

        self.print_all.print_all_options = true;
        self.plot_ui.plot_dialog.paper_space = true;
        self.plot_ui.plot_dialog.area = "Layout".into();

        task
    }

    pub(in crate::app) fn print_all_pages(&mut self) -> Result<Vec<crate::output::pdf_export::PdfPageInput>, String> {
        self.before_plot();
        if self.print_all.print_all_save_to_layouts {
            self.save_print_all_setups_to_layouts()?;
        }
        let available = self.tabs[self.active_tab].scene.layout_names();
        let ticked: Vec<String> = self
            .print_all.print_all_layouts
            .iter()
            .filter(|(name, checked)| *checked && available.contains(name))
            .map(|(name, _)| name.clone())
            .collect();
        let mut selected: Vec<(String, Option<SheetSetup>)> = Vec::with_capacity(ticked.len());
        for name in ticked {
            // The named page setup or the paper chosen for the layout, else
            // its own page setup.
            let setup = match self.print_all.setup_choice(&name) {
                crate::ui::window::print_all::SetupChoice::Named(setup) => Some(
                    self.tabs[self.active_tab]
                        .scene
                        .page_setup_get(&setup)
                        .ok_or_else(|| {
                            let name = &setup;
                            crate::tf!("the drawing has no page setup named '{name}'.").into_owned()
                        })?
                        .into(),
                ),
                _ => self.page_setup_on_paper(&name)?,
            };
            selected.push((name, setup));
        }
        if selected.is_empty() {
            return Err(crate::t!("Select at least one layout.").into_owned());
        }
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut pages = self.plot_layout_pages(&selected)?;
        #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
        let names: Vec<String> = selected.into_iter().map(|(name, _)| name).collect();
        #[cfg(not(target_arch = "wasm32"))]
        link_layouts_within(
            &mut pages,
            &names,
            self.tabs[self.active_tab].current_path.as_deref(),
        );
        Ok(pages)
    }

    pub(in crate::app) fn on_print_all_pdf_path_some(&mut self, path: std::path::PathBuf) -> Task<Message> {
        let dialog = self.plot_ui.plot_dialog.clone();
        let pages = match self.print_all_pages() {
            Ok(pages) => pages,
            Err(error) => {
                self.command_line.push_error(&error);
                return Task::none();
            }
        };
        let worker_path = path.clone();
        let fallback_style = self.dialog_plot_style(&dialog);
        self.save_config();
        self.close_active_modal();
        let work = move || {
            crate::output::pdf_export::export_plot_pdf_pages(
                &pages,
                &worker_path,
                fallback_style.as_ref(),
            )
            .map(|_| {
                crate::tf!(
                    "Exported {} layouts to {}",
                    pages.len(),
                    worker_path.display()
                )
                .into_owned()
            })
            .map_err(|error| crate::tf!("Export failed: {error}").into_owned())
        };
        self.run_print_all_work(dialog.background_publish, work)
    }

    pub(in crate::app) fn on_print_all_print(&mut self) -> Task<Message> {
        let dialog = self.plot_ui.plot_dialog.clone();
        let pages = match self.print_all_pages() {
            Ok(pages) => pages,
            Err(error) => {
                self.command_line.push_error(&error);
                return Task::none();
            }
        };
        self.save_config();
        self.close_active_modal();
        // The web build has no system printers: render every layout into one
        // PDF and open it in a browser tab for the browser print dialog.
        #[cfg(target_arch = "wasm32")]
        {
            let stem = self.active_stem("_layouts");
            let work = move || {
                crate::output::print_to_printer::preview_pages_pdf(&stem, &pages)
                    .map(|_| crate::t!("Opened plot preview.").into_owned())
                    .map_err(|e| crate::tf!("Preview failed: {e}").into_owned())
            };
            self.run_print_all_work(true, work)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let options = self.plot_print_options(&dialog);
            let fallback_style = self.dialog_plot_style(&dialog);
            let temp_path = crate::output::print_to_printer::temp_pdf_path("print_all");
            self.command_line
                .push_info(crate::t!("Sending selected layouts to the system printer…").as_ref());
            let work = move || {
                crate::output::pdf_export::export_pdf_pages(&pages, &temp_path, fallback_style.as_ref())
                    .and_then(|_| {
                        crate::output::print_to_printer::print_existing_pdf(&temp_path, &options)
                    })
                    .map(|printer| {
                        crate::tf!("Sent {} layouts to printer: {printer}", pages.len())
                            .into_owned()
                    })
                    .map_err(|error| crate::tf!("Print failed: {error}").into_owned())
            };
            self.run_print_all_work(true, work)
        }
    }
}
