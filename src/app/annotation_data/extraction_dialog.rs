//! The data extraction wizard.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn open_data_extraction(&mut self) {
        self.open_data_extraction_with(ExtractionSettings::NextToDrawing);
    }

    /// ATTEXT opens the extraction wizard on an unsaved drawing too: unlike
    /// DATAEXTRACTION it does not need to persist a `.dxex` settings file next
    /// to the drawing, so the unsaved-drawing notice is not shown.
    pub(in crate::app) fn open_attext(&mut self) {
        self.open_data_extraction_with(ExtractionSettings::SessionOnly);
    }

    fn open_data_extraction_with(&mut self, settings: ExtractionSettings) {
        let i = self.active_tab;
        // DATAEXTRACTION keeps its settings next to the drawing and lists the
        // drawing among its sources, so it needs a saved drawing. ATTEXT's
        // settings live for this session only and need no saved path.
        if matches!(settings, ExtractionSettings::NextToDrawing)
            && self.tabs[i].current_path.is_none()
        {
            self.reset_annotation_modal(ModalKind::DataExtractionUnsaved);
            return;
        }
        let doc = &self.tabs[i].scene.session.document;
        let selection_handles = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(handle, _)| handle)
            .collect::<Vec<_>>();
        self.data_links.data_extraction = DataExtractionState {
            selection_handles,
            table_styles: table_styles(doc),
            table_style: doc.header.current_table_style_name.clone(),
            ..Default::default()
        };
        self.reset_annotation_modal(ModalKind::DataExtraction);
    }

    /// Save in the unsaved-drawing notice: pick where the drawing goes.
    pub(in crate::app) fn on_data_extraction_save_drawing(&mut self) -> Task<Message> {
        let name = format!("{}.dwg", self.tabs[self.active_tab].tab_display_name());
        Task::perform(
            async move {
                let handle = crate::sys::file_dialog()
                    .set_title(crate::t!("Save Drawing As").as_ref())
                    .add_filter(crate::t!("Drawing (*.dwg)").as_ref(), &["dwg"])
                    .set_file_name(&name)
                    .save_file()
                    .await?;
                Some(crate::sys::handle_path(&handle))
            },
            |v0| Message::DataExtraction(DataExtractionMsg::SaveDrawingResult(v0)),
        )
    }

    /// The drawing's new file: save it there, then open the wizard.
    pub(in crate::app) fn on_data_extraction_save_drawing_result(
        &mut self,
        path: Option<PathBuf>,
    ) -> Task<Message> {
        let Some(path) = path else {
            return Task::none();
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let i = self.active_tab;
            if let Err(error) = self.save_tab_synchronously_protected(i, path, true) {
                self.command_line.push_error(&error.to_string());
                return Task::none();
            }
            self.open_data_extraction();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = path;
        Task::none()
    }

    /// -DATAEXTRACTION with a settings file: run that extraction on the
    /// drawing — its external file, then its table at a picked point.
    pub(in crate::app) fn run_extraction_template(&mut self, path: &str) {
        let i = self.active_tab;
        let mut state = DataExtractionState {
            settings_path: path.to_string(),
            ..DataExtractionState::default()
        };
        if let Err(error) = load_extraction_settings(&mut state) {
            self.command_line.push_error(&error);
            return;
        }
        let rows = match rerun_extraction(
            &self.tabs[i].scene.session.document,
            self.tabs[i].current_path.as_deref(),
            path,
        ) {
            Ok(rows) => rows,
            Err(error) => {
                self.command_line.push_error(&error);
                return;
            }
        };
        if state.output_file && !state.output_path.trim().is_empty() {
            // A relative output file goes next to the drawing.
            let mut file = PathBuf::from(state.output_path.trim());
            if let Some(dir) = self.tabs[i]
                .current_path
                .as_deref()
                .and_then(std::path::Path::parent)
                .filter(|_| file.is_relative())
            {
                file = dir.join(file);
            }
            match write_extraction_file(&file, &rows) {
                Ok(()) => self.command_line.push_output(
                    crate::tf!(
                        "External file \"{}\" was successfully created.",
                        file.display()
                    )
                    .as_ref(),
                ),
                Err(error) => self.command_line.push_error(&error),
            }
        }
        if state.output_table {
            let saved = std::mem::replace(&mut self.data_links.data_extraction, state);
            let table = self.extraction_table(&rows);
            self.data_links.data_extraction = saved;
            let command = crate::modules::annotate::data_link::DataLinkPlaceCommand::extraction(
                table,
                path.to_string(),
            );
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
        }
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn on_data_extraction_field(&mut self, field: DataExtractionField) -> Task<Message> {
        let default_output = matches!(field, DataExtractionField::OutputFile(true))
            .then(|| self.default_extraction_output());
        if self.data_links.data_extraction.set_field(field, default_output) {
            self.update_extraction_preview();
        }
        Task::none()
    }

    fn refresh_extraction_objects(&mut self) -> Result<(), String> {
        let state = self.data_links.data_extraction.clone();
        let selected = state
            .selection_handles
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        let mut catalog = ObjectCatalog::new();
        let current = &self.tabs[self.active_tab].scene.session.document;
        match state.source {
            ExtractionSource::CurrentDrawing => collect_object_catalog(current, None, &mut catalog),
            ExtractionSource::CurrentSelection => {
                collect_object_catalog(current, Some(&selected), &mut catalog)
            }
            ExtractionSource::DrawingsAndFolders => {
                if state.include_current {
                    collect_object_catalog(current, None, &mut catalog);
                }
                for_each_extraction_document(&state, |document, _| {
                    collect_object_catalog(document, None, &mut catalog);
                })?;
            }
        }
        let mut previous = self
            .data_links.data_extraction
            .objects
            .iter()
            .map(|item| (item.name.to_ascii_lowercase(), item.checked))
            .collect::<BTreeMap<_, _>>();
        if let Some(saved) = self.data_links.data_extraction.saved_objects.take() {
            for name in catalog.keys() {
                previous.insert(
                    name.to_ascii_lowercase(),
                    saved.is_empty() || saved.contains(name),
                );
            }
        }
        let objects = objects_from_catalog(catalog, &previous);
        self.data_links.data_extraction.objects = objects;
        Ok(())
    }

    fn refresh_extraction_properties(&mut self) {
        let mut previous = self
            .data_links.data_extraction
            .properties
            .iter()
            .map(|item| (item.key.clone(), item.checked))
            .collect::<BTreeMap<_, _>>();
        if let Some(saved) = self.data_links.data_extraction.saved_properties.take() {
            for object in &self.data_links.data_extraction.objects {
                for (key, _, _) in &object.properties {
                    previous.insert(key.clone(), saved.is_empty() || saved.contains(key));
                }
            }
        }
        let (properties, categories) = extraction_properties(&self.data_links.data_extraction, &previous);
        self.data_links.data_extraction.categories = categories;
        self.data_links.data_extraction.properties = properties;
    }

    fn update_extraction_preview(&mut self) {
        match extraction_preview(
            &self.data_links.data_extraction,
            &self.tabs[self.active_tab].scene.session.document,
            self.tabs[self.active_tab].current_path.as_deref(),
        ) {
            Ok(rows) => {
                self.data_links.data_extraction.preview = rows;
                self.data_links.data_extraction.error.clear();
            }
            Err(error) => self.data_links.data_extraction.error = error,
        }
    }

    pub(in crate::app) fn on_data_extraction_next(&mut self) -> Task<Message> {
        self.data_links.data_extraction.error.clear();
        match self.data_links.data_extraction.page {
            ExtractionPage::Begin => {
                if self.data_links.data_extraction.settings_path.trim().is_empty() {
                    return self.on_data_extraction_browse_settings();
                }
                if self.data_links.data_extraction.begin != ExtractionBegin::New {
                    if let Err(error) = load_extraction_settings(&mut self.data_links.data_extraction) {
                        self.data_links.data_extraction.error = error;
                        return Task::none();
                    }
                }
                self.data_links.data_extraction.page = ExtractionPage::Source;
            }
            ExtractionPage::Source => {
                if self.data_links.data_extraction.source == ExtractionSource::CurrentSelection
                    && self.data_links.data_extraction.selection_handles.is_empty()
                {
                    self.data_links.data_extraction.error =
                        crate::t!("No objects were selected when the wizard opened.").into_owned();
                    return Task::none();
                }
                if self.data_links.data_extraction.source == ExtractionSource::DrawingsAndFolders
                    && !self.data_links.data_extraction.include_current
                    && self.data_links.data_extraction.source_files.is_empty()
                {
                    self.data_links.data_extraction.error =
                        crate::t!("Add a drawing or include the current drawing.").into_owned();
                    return Task::none();
                }
                if let Err(error) = self.refresh_extraction_objects() {
                    self.data_links.data_extraction.error = error;
                    return Task::none();
                }
                if self.data_links.data_extraction.objects.is_empty() {
                    self.data_links.data_extraction.error =
                        crate::t!("No extractable objects were found in the selected source.")
                            .into_owned();
                    return Task::none();
                }
                self.data_links.data_extraction.page = ExtractionPage::Objects;
            }
            ExtractionPage::Objects => {
                if !self
                    .data_links.data_extraction
                    .objects
                    .iter()
                    .any(|value| value.checked && self.data_links.data_extraction.shows_object(value))
                {
                    self.data_links.data_extraction.error =
                        crate::t!("Select at least one object type.").into_owned();
                    return Task::none();
                }
                self.refresh_extraction_properties();
                self.data_links.data_extraction.page = ExtractionPage::Properties;
            }
            ExtractionPage::Properties => {
                if !self
                    .data_links.data_extraction
                    .properties
                    .iter()
                    .any(|value| value.checked)
                {
                    self.data_links.data_extraction.error =
                        crate::t!("Select at least one property.").into_owned();
                    return Task::none();
                }
                self.data_links.data_extraction.page = ExtractionPage::Refine;
                self.update_extraction_preview();
            }
            ExtractionPage::Refine => {
                self.update_extraction_preview();
                if self.data_links.data_extraction.error.is_empty() {
                    self.data_links.data_extraction.page = ExtractionPage::Output;
                }
            }
            ExtractionPage::Output => {
                if !self.data_links.data_extraction.output_table && !self.data_links.data_extraction.output_file {
                    self.data_links.data_extraction.error =
                        crate::t!("Choose at least one output.").into_owned();
                    return Task::none();
                }
                if self.data_links.data_extraction.output_file
                    && self.data_links.data_extraction.output_path.trim().is_empty()
                {
                    return self.on_data_extraction_browse_output();
                }
                self.data_links.data_extraction.page = if self.data_links.data_extraction.output_table {
                    ExtractionPage::TableStyle
                } else {
                    ExtractionPage::Finish
                };
            }
            ExtractionPage::TableStyle => self.data_links.data_extraction.page = ExtractionPage::Finish,
            ExtractionPage::Finish => return self.on_data_extraction_finish(),
        }
        Task::none()
    }

    pub(in crate::app) fn on_data_extraction_browse_settings(&mut self) -> Task<Message> {
        let save = self.data_links.data_extraction.begin == ExtractionBegin::New;
        Task::perform(
            async move {
                let dialog = crate::sys::file_dialog()
                    .set_title(
                        if save {
                            crate::t!("Save Data Extraction As")
                        } else {
                            crate::t!("Data Extraction Settings")
                        }
                        .as_ref(),
                    )
                    .add_filter(crate::t!("Data Extraction Settings").as_ref(), &["dxex"])
                    .add_filter(crate::t!("All Files").as_ref(), &["*"]);
                let handle = if save {
                    dialog.set_file_name("extraction.dxex").save_file().await
                } else {
                    dialog.pick_file().await
                };
                let handle = handle?;
                let path = crate::sys::handle_path(&handle);
                // Loading settings in the browser: the picked .dxex has no
                // path to read back from, so its bytes are kept for the load
                // that follows this message.
                #[cfg(target_arch = "wasm32")]
                if !save {
                    let fresh = register_picked_source(
                        &path.to_string_lossy(),
                        Arc::new(handle.read().await),
                    );
                    if !fresh {
                        return None;
                    }
                }
                Some(path)
            },
            |v0| Message::DataExtraction(DataExtractionMsg::BrowseSettingsResult(v0)),
        )
    }

    pub(in crate::app) fn on_data_extraction_browse_settings_result(
        &mut self,
        path: Option<PathBuf>,
    ) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        if let Some(name) = take_last_collision().take() {
            self.data_links.data_extraction.error = crate::tf!(
                "\"{name}\" is already loaded with different contents; the existing file was kept."
            )
            .into_owned();
        }
        if let Some(path) = path {
            self.data_links.data_extraction.settings_path = path.to_string_lossy().into_owned();
            if self.data_links.data_extraction.begin != ExtractionBegin::New {
                if let Err(error) = load_extraction_settings(&mut self.data_links.data_extraction) {
                    self.data_links.data_extraction.error = error;
                    return Task::none();
                }
            }
            self.data_links.data_extraction.page = ExtractionPage::Source;
        }
        Task::none()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn on_data_extraction_add_drawings(&mut self) -> Task<Message> {
        Task::perform(
            async {
                Ok(crate::sys::file_dialog()
                    .set_title(crate::t!("Add Drawings").as_ref())
                    .add_filter(
                        crate::t!("CAD Files").as_ref(),
                        &["dwg", "dxf", "DWG", "DXF"],
                    )
                    .add_filter(crate::t!("All Files").as_ref(), &["*"])
                    .pick_files()
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|handle| crate::sys::handle_path(&handle))
                    .collect())
            },
            |v0| Message::DataExtraction(DataExtractionMsg::AddDrawingsResult(v0)),
        )
    }

    /// Web: the picked drawings have no paths to re-open later, so each one is
    /// parsed on the shared worker right here and the document registered
    /// under its name — the pipeline then reads the registry instead of the
    /// filesystem. The first file that fails to parse aborts the add with the
    /// same `name: error` shape the native refresh reports.
    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn on_data_extraction_add_drawings(&mut self) -> Task<Message> {
        Task::perform(
            async {
                let handles = crate::sys::file_dialog()
                    .set_title(crate::t!("Add Drawings").as_ref())
                    .add_filter(
                        crate::t!("CAD Files").as_ref(),
                        &["dwg", "dxf", "DWG", "DXF"],
                    )
                    .add_filter(crate::t!("All Files").as_ref(), &["*"])
                    .pick_files()
                    .await
                    .unwrap_or_default();
                // Each picked file becomes a full parsed document held in
                // the registry for the session; a bound keeps a giant
                // multi-pick from exhausting the wasm heap (tab death).
                const MAX_EXTRACTION_SOURCES: usize = 16;
                if handles.len() > MAX_EXTRACTION_SOURCES {
                    return Err(crate::tf!(
                        "At most {MAX_EXTRACTION_SOURCES} drawings can be added in the browser."
                    )
                    .into_owned());
                }
                let mut paths = Vec::new();
                for handle in handles {
                    let name = handle.file_name();
                    let bytes = handle.read().await;
                    let document = crate::io::parse_drawing_bytes_web(&name, &bytes)
                        .await
                        .map_err(|error| format!("{name}: {error}"))?;
                    register_extraction_document(&name, document);
                    paths.push(PathBuf::from(name));
                }
                Ok(paths)
            },
            |v0| Message::DataExtraction(DataExtractionMsg::AddDrawingsResult(v0)),
        )
    }

    pub(in crate::app) fn on_data_extraction_add_drawings_result(
        &mut self,
        paths: Vec<PathBuf>,
    ) -> Task<Message> {
        for path in paths {
            let text = path.to_string_lossy().into_owned();
            if !self
                .data_links.data_extraction
                .source_files
                .iter()
                .any(|value| value.eq_ignore_ascii_case(&text))
            {
                self.data_links.data_extraction.source_files.push(text);
            }
        }
        Task::none()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn on_data_extraction_add_folder(&mut self) -> Task<Message> {
        Task::perform(
            async {
                crate::sys::file_dialog()
                    .set_title(crate::t!("Add Drawing Folder").as_ref())
                    .pick_folder()
                    .await
                    .map(|handle| crate::sys::handle_path(&handle))
            },
            |v0| Message::DataExtraction(DataExtractionMsg::AddFolderResult(v0)),
        )
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn on_data_extraction_add_folder(&mut self) -> Task<Message> {
        Task::none()
    }

    pub(in crate::app) fn on_data_extraction_add_folder_result(
        &mut self,
        path: Option<PathBuf>,
    ) -> Task<Message> {
        if let Some(path) = path {
            let text = path.to_string_lossy().into_owned();
            if !self
                .data_links.data_extraction
                .source_files
                .iter()
                .any(|value| value.eq_ignore_ascii_case(&text))
            {
                self.data_links.data_extraction.source_files.push(text);
            }
        }
        Task::none()
    }

    pub(in crate::app) fn on_data_extraction_browse_output(&mut self) -> Task<Message> {
        Task::perform(
            async {
                crate::sys::file_dialog()
                    .set_title(crate::t!("Save Data Extraction").as_ref())
                    .set_file_name("extraction.csv")
                    .add_filter(crate::t!("CSV").as_ref(), &["csv"])
                    .add_filter(crate::t!("Tab-separated text").as_ref(), &["txt"])
                    .add_filter(crate::t!("All Files").as_ref(), &["*"])
                    .save_file()
                    .await
                    .map(|handle| crate::sys::handle_path(&handle))
            },
            |v0| Message::DataExtraction(DataExtractionMsg::BrowseOutputResult(v0)),
        )
    }

    pub(in crate::app) fn on_data_extraction_browse_output_result(
        &mut self,
        path: Option<PathBuf>,
    ) -> Task<Message> {
        if let Some(path) = path {
            self.data_links.data_extraction.output_path = path.to_string_lossy().into_owned();
            self.data_links.data_extraction.output_file = true;
            if self.data_links.data_extraction.page == ExtractionPage::Output {
                self.data_links.data_extraction.page = if self.data_links.data_extraction.output_table {
                    ExtractionPage::TableStyle
                } else {
                    ExtractionPage::Finish
                };
            }
        }
        Task::none()
    }

    pub(in crate::app) fn on_data_extraction_finish(&mut self) -> Task<Message> {
        self.update_extraction_preview();
        if !self.data_links.data_extraction.error.is_empty() {
            return Task::none();
        }
        if let Err(error) = save_extraction_settings(&self.data_links.data_extraction) {
            self.data_links.data_extraction.error = error;
            return Task::none();
        }
        let rows = self.data_links.data_extraction.preview.clone();
        if self.data_links.data_extraction.output_file {
            let path = PathBuf::from(self.data_links.data_extraction.output_path.trim());
            if let Err(error) = write_extraction_file(&path, &rows) {
                self.data_links.data_extraction.error = error;
                return Task::none();
            }
            self.command_line.push_output(
                crate::tf!(
                    "External file \"{}\" was successfully created.",
                    path.display()
                )
                .as_ref(),
            );
        }
        let i = self.active_tab;
        self.active_modal = None;
        self.reset_modal_geometry();
        if self.data_links.data_extraction.output_table {
            let table = self.extraction_table(&rows);
            let settings = self.data_links.data_extraction.settings_path.trim().to_string();
            let command = crate::modules::annotate::data_link::DataLinkPlaceCommand::extraction(
                table, settings,
            );
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
        } else {
            self.ribbon.deactivate_tool();
        }
        Task::none()
    }

    /// The extraction table: a title row (empty when no title was given),
    /// the column headers, then the data, in the chosen table and cell
    /// styles, each column as wide as its longest entry.
    fn extraction_table(&self, rows: &[Vec<String>]) -> document::entities::Table {
        let state = &self.data_links.data_extraction;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let style = doc
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                ObjectType::TableStyle(style)
                    if style.name.eq_ignore_ascii_case(&state.table_style) =>
                {
                    Some((*handle, style))
                }
                _ => None,
            });
        let body: Vec<Vec<String>> = if state.property_headers {
            rows.to_vec()
        } else {
            rows.iter().skip(1).cloned().collect()
        };
        let columns = body.iter().map(Vec::len).max().unwrap_or(1).max(1);
        // Title, header and data rows each use their own text style and height.
        let (text_heights, fonts, margins) = match style {
            Some((_, table_style)) => {
                let rows = [
                    &table_style.title_row_style,
                    &table_style.header_row_style,
                    &table_style.data_row_style,
                ];
                (
                    rows.map(|row| row.text_height.max(1.0e-6)),
                    rows.map(|row| {
                        crate::entities::text_support::resolve_text_style(&row.text_style_name, doc)
                            .font_name
                    }),
                    (table_style.horizontal_margin, table_style.vertical_margin),
                )
            }
            None => {
                let font =
                    crate::entities::text_support::resolve_text_style("Standard", doc).font_name;
                (
                    [0.25, 0.25, 0.18],
                    [font.clone(), font.clone(), font],
                    (0.06, 0.06),
                )
            }
        };
        // A text's extent: from the left of its ink or pen origin to the right
        // of its ink or pen advance, and the height of its ink.
        let extent = |text: &str, slot: usize| -> Option<(f64, f64)> {
            let bounds = crate::entities::text_support::text_local_bounds(
                &fonts[slot],
                text,
                text_heights[slot] as f32,
                1.0,
                0.0,
            )?;
            let width = bounds.advance.max(bounds.ink_max[0]) - bounds.ink_min[0].min(0.0);
            let height = (bounds.ink_max[1] - bounds.ink_min[1]).max(0.0);
            Some((f64::from(width), f64::from(height)))
        };
        let header = usize::from(state.property_headers);
        let slot_of = |row_index: usize| if row_index < header { 1 } else { 2 };
        // A row is as high as its tallest text ink, but at least a line and a
        // third of its text height, plus both vertical margins (measured:
        // Arial 4 -> 6.333 with 0.5 margins; Times 3 -> 5.034 / 5.032 by the
        // row's own letters; empty title row -> a line and a third).
        let row_height = |slot: usize, texts: &[String]| {
            let ink = texts
                .iter()
                .filter_map(|text| extent(text, slot))
                .map(|(_, height)| height)
                .fold(0.0_f64, f64::max);
            ink.max(text_heights[slot] * 4.0 / 3.0) + 2.0 * margins.1
        };
        let mut table = TableBuilder::new(body.len() + 1, columns)
            .at(Vector3::new(0.0, 0.0, 0.0))
            .row_height(row_height(2, &[]))
            .column_width(2.0)
            .build();
        table.table_style_handle = style.map(|(handle, _)| handle);
        let title = state.table_title.trim().to_string();
        table.set_cell_text(0, 0, &title);
        if columns > 1 {
            table.merge_cells(CellRange::new(0, 0, 0, columns - 1));
        }
        for (row_index, row) in body.iter().enumerate() {
            for (column_index, value) in row.iter().enumerate() {
                table.set_cell_text(row_index + 1, column_index, value);
            }
        }
        // A column is as wide as its widest text (header included) and five
        // horizontal cell margins (measured with Arial, Times, txt and simplex
        // at text heights 2.5 to 5 and margins 0.5 to 2.5: exact to 1e-4).
        for (column_index, column) in table.columns.iter_mut().enumerate() {
            let widest = body
                .iter()
                .enumerate()
                .filter_map(|(row_index, row)| {
                    row.get(column_index)
                        .and_then(|value| extent(value, slot_of(row_index)))
                })
                .map(|(width, _)| width)
                .fold(0.0_f64, f64::max);
            column.width = widest + 5.0 * margins.0;
        }
        let title_texts: &[String] = if title.is_empty() {
            &[]
        } else {
            std::slice::from_ref(&title)
        };
        let heights: Vec<f64> = std::iter::once(row_height(0, title_texts))
            .chain(
                body.iter()
                    .enumerate()
                    .map(|(row_index, row)| row_height(slot_of(row_index), row)),
            )
            .collect();
        for (row, height) in table.rows.iter_mut().zip(&heights) {
            row.height = *height;
        }
        if let Some((_, table_style)) = style {
            let names = [
                state.title_cell_style.as_str(),
                if state.property_headers {
                    state.header_cell_style.as_str()
                } else {
                    state.data_cell_style.as_str()
                },
                state.data_cell_style.as_str(),
            ];
            for (row_index, row) in table.rows.iter_mut().enumerate() {
                let slot = row_index.min(2);
                row.style = Some(crate::modules::annotate::table_cmd::selected_row_style(
                    table_style,
                    names[slot],
                ));
            }
        }
        table
    }

    /// The external file the extraction suggests: the drawing's name as a
    /// workbook beside the drawing.
    fn default_extraction_output(&self) -> String {
        let tab = &self.tabs[self.active_tab];
        let stem = tab
            .current_path
            .as_deref()
            .and_then(|path| path.file_stem())
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| tab.tab_display_name());
        let folder = tab
            .current_path
            .as_deref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
            .unwrap_or_default();
        folder
            .join(format!("{stem}.xlsx"))
            .to_string_lossy()
            .into_owned()
    }
}
