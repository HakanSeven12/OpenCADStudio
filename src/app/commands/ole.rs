//! INSERTOBJ, OLELINKS and the OLE variables (OLEHIDE, OLEQUALITY,
//! OLESTARTUP, OLEFRAME, MSOLESCALE); the Properties edits of an OLE
//! object's size, scales and aspect lock; editing an embedded document in
//! its own program.

use crate::app::{Message, OpenCADStudio};
use crate::entities::ole2frame::{self, FrameState};
use document::{EntityType, Handle};
use iced::Task;
use crate::ui::messages::FileImportMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::BackgroundMsg;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["MSOLESCALE", "OLEFRAME", "OLEHIDE", "OLEQUALITY", "OLESTARTUP"]));

#[cfg(not(target_arch = "wasm32"))]
impl OpenCADStudio {
    /// A double-clicked OLE object or `OLEOPEN`: asks first, since the
    /// embedded file can be an executable or macro-enabled document and the
    /// drawing may come from anyone. Enter answers No; Yes runs
    /// `OLEOPEN <handle>`. `None` for an object that carries no extractable
    /// document or package.
    pub(in crate::app) fn ask_open_ole_package(
        &mut self,
        i: usize,
        handle: Handle,
    ) -> Option<Task<Message>> {
        let Some(EntityType::Ole2Frame(ole)) = self.tabs[i].scene.session.document.get_entity(handle)
        else {
            return None;
        };
        let extracted = crate::io::ole_embed::extract_ole_file(ole)?;
        if is_runnable_file(&extracted.file.name) {
            self.refuse_runnable_ole(&extracted.file.name);
            return Some(Task::none());
        }
        let prompt = crate::tr!("ole-props", "open-package", name = extracted.file.name);
        let flow: crate::command::PromptFlow = Box::new(move |answers| {
            let mut q = crate::command::PromptAnswers::new(answers);
            match q.yes_no(prompt.clone(), false) {
                Ok(true) => crate::command::PromptStep::Run(format!("OLEOPEN {:X}", handle.value())),
                Ok(false) => crate::command::PromptStep::Finish,
                Err(step) => step,
            }
        });
        use crate::command::CadCommand as _;
        let c = crate::command::ScriptPromptCommand::new("OLEOPEN", flow);
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        self.tabs[i].active_cmd = Some(Box::new(c));
        Some(Task::none())
    }

    /// The OLE document confirmed: its file is unpacked and opened in the
    /// program for its type, then watched; each save there embeds it again.
    /// `None` for an object that carries no extractable document or package.
    pub(in crate::app) fn edit_ole_package(
        &mut self,
        i: usize,
        handle: Handle,
    ) -> Option<Task<Message>> {
        let Some(EntityType::Ole2Frame(ole)) = self.tabs[i].scene.session.document.get_entity(handle)
        else {
            return None;
        };
        let extracted = crate::io::ole_embed::extract_ole_file(ole)?;
        let file = extracted.file;
        // `OLEOPEN <handle>` from a script skips the prompt; still no programs.
        if is_runnable_file(&file.name) {
            self.refuse_runnable_ole(&file.name);
            return Some(Task::none());
        }
        let tab = self.tabs[i].id;
        let dir = std::env::temp_dir().join(format!(
            "ocs-ole-{}-{tab}-{:X}",
            std::process::id(),
            handle.value()
        ));
        // The label names the file; a path in it is no place to write to.
        let name = std::path::Path::new(&file.name)
            .file_name()
            .map_or_else(|| "object".into(), |name| name.to_os_string());
        let path = dir.join(name);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, &file.bytes))
        {
            self.command_line.push_error(&format!("OLE: {e}"));
            return Some(Task::none());
        }
        mark_downloaded(&path);
        let seen = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        self.ole_edits
            .retain(|(t, h, ..)| !(*t == tab && *h == handle));
        self.ole_edits.push((tab, handle, path.clone(), seen));
        Some(crate::sys::open_local_path(&path, self.windows.main_window))
    }

    fn refuse_runnable_ole(&mut self, name: &str) {
        self.command_line.push_error(&crate::tf!(
            "OLEOPEN: the embedded file '{}' is a program or script and is not opened. Save it with OLEEXPORT and check it before you run it.",
            name
        ));
    }

    /// Every XNOTIFYTIME minutes: an attached drawing reference whose file
    /// changed since it was loaded is reported once, with how to reload it.
    pub(in crate::app) fn poll_xref_changes(&mut self) {
        let mut changed = Vec::new();
        for tab in &mut self.tabs {
            let Some(base_dir) = tab.current_path.as_ref().and_then(|p| p.parent()) else {
                continue;
            };
            let entries = crate::io::xref::collect_entries_with_prev(
                &tab.scene.session.document,
                base_dir,
                tab.xref_unloaded.as_set(),
                &tab.xref_stat_cache.0,
            );
            for e in &entries {
                if e.parent_key.is_some() || e.kind != crate::io::xref_model::RefKind::DwgXref {
                    continue;
                }
                if e.status != crate::io::xref_model::RefStatus::Stale {
                    tab.xref_notified.remove(&e.key);
                } else if tab.xref_notified.insert(e.key) {
                    changed.push(e.name.clone());
                }
            }
        }
        for name in changed {
            self.command_line.push_info(
                crate::tf!(
                    "XREF: '{}' changed on disk and needs reloading (XREF Reload {}, or Reload in External References).",
                    name,
                    name.replace(' ', "?")
                )
                .as_ref(),
            );
        }
    }

    /// Every second while documents are open for editing: a file saved since
    /// is drawn again off the executor and embedded in its object.
    pub(in crate::app) fn poll_ole_edits(&mut self) -> Task<Message> {
        let open: Vec<u64> = self.tabs.iter().map(|tab| tab.id).collect();
        self.ole_edits.retain(|(tab, ..)| open.contains(tab));
        let mut tasks = Vec::new();
        for (tab, handle, path, seen) in &mut self.ole_edits {
            let now = std::fs::metadata(&*path).and_then(|m| m.modified()).ok();
            if now.is_none() || now == *seen {
                continue;
            }
            *seen = now;
            let (tab, handle, path) = (*tab, *handle, path.clone());
            let (tx, rx) = iced::futures::channel::oneshot::channel();
            std::thread::spawn(move || {
                let _ = tx.send(crate::io::ole_embed::EmbeddedImage::from_document(&path));
            });
            tasks.push(Task::perform(rx, move |result| {
                Message::Background(BackgroundMsg::OleEditRendered(
                    tab,
                    handle,
                    result.unwrap_or_else(|_| Err("Cancelled".into())),
                ))
            }));
        }
        Task::batch(tasks)
    }

    /// The document saved in its program, drawn again: it goes into its
    /// object, which keeps its frame, as one undoable step.
    pub(in crate::app) fn on_ole_edit_rendered(
        &mut self,
        tab: u64,
        handle: Handle,
        result: Result<crate::io::ole_embed::EmbeddedImage, String>,
    ) -> Task<Message> {
        let Some(i) = self.tabs.iter().position(|t| t.id == tab) else {
            return Task::none();
        };
        match result {
            Ok(image) => self.apply_property_op(i, "OLE", &[handle], |app, handle| {
                if let Some(EntityType::Ole2Frame(ole)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    ole.storage = crate::io::ole_embed::build_embedded_ole(
                        &image,
                        ole.upper_left_corner,
                        ole.lower_right_corner,
                    )
                    .storage;
                }
            }),
            Err(e) => self.command_line.push_error(&format!("OLE: {e}")),
        }
        Task::none()
    }
}

/// An integer OLE variable: its range and the message a value outside it
/// gets (the prompt then asks again).
fn integer_range(name: &str) -> Option<(i16, i16, &'static str)> {
    Some(match name {
        "OLEHIDE" | "OLEQUALITY" => (0, 3, "Requires an integer between 0 and 3."),
        "OLESTARTUP" => (0, 1, "Requires 0 or 1 only."),
        "OLEFRAME" => (0, 2, "Requires an integer between 0 and 2."),
        _ => return None,
    })
}

impl OpenCADStudio {
    pub(super) fn dispatch_ole(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
        let verb = verb.trim_start_matches(['_', '.']).to_ascii_uppercase();
        let rest = rest.trim();
        if verb == "SETVAR" {
            let (name, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let name = name.to_ascii_uppercase();
            if integer_range(&name).is_some() || name == "MSOLESCALE" {
                if value.trim().is_empty() {
                    return Some(Task::none());
                }
                return Some(self.set_ole_variable(i, &name, Some(value.trim())));
            }
            return None;
        }
        match verb.as_str() {
            "OLEOPEN" => Some(self.run_ole_open(i, rest)),
            "OLETOTABLE" => Some(self.run_ole_to_table(i, rest)),
            "OLEEXPORT" => Some(self.run_ole_export(i, rest)),
            "INSERTOBJ" => Some(Task::perform(
                crate::io::pick_insert_object(),
                |v0| Message::FileImport(FileImportMsg::InsertObjectResult(v0)),
            )),
            // Linked OLE objects and their sources; nothing when there are none.
            "OLELINKS" => {
                let links: Vec<String> = self.tabs[i]
                    .scene
                    .session.document
                    .entities()
                    .filter_map(|entity| match entity {
                        EntityType::Ole2Frame(ole)
                            if ole.ole_object_type == document::entities::OleObjectType::Link =>
                        {
                            Some(ole.source_application.clone())
                        }
                        _ => None,
                    })
                    .collect();
                for (n, source) in links.iter().enumerate() {
                    self.command_line
                        .push_output(&format!("{}.  {source}", n + 1));
                }
                Some(Task::none())
            }
            name if integer_range(name).is_some() || name == "MSOLESCALE" => {
                let value = (!rest.is_empty()).then_some(rest);
                Some(self.set_ole_variable(i, name, value))
            }
            _ => None,
        }
    }

    fn start_ole_selection(&mut self, i: usize, action: &'static str) -> Task<Message> {
        use crate::command::CadCommand as _;
        let command =
            crate::modules::annotate::annotation_scale::AnnotationScaleSelectionCommand::objects(
                action,
            );
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    fn selected_ole_handles(&self, i: usize) -> Vec<Handle> {
        self.tabs[i]
            .scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| {
                matches!(
                    self.tabs[i].scene.session.document.get_entity(*handle),
                    Some(EntityType::Ole2Frame(_))
                )
            })
            .collect()
    }

    fn run_ole_open(&mut self, i: usize, rest: &str) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (i, rest);
            self.command_line.push_error(
                crate::t!("OLEOPEN: opening embedded files in an external application requires the desktop app.").as_ref(),
            );
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !rest.is_empty() {
                if let Some(handle) = u64::from_str_radix(rest, 16).ok().map(Handle::new) {
                    return self.edit_ole_package(i, handle).unwrap_or_else(Task::none);
                }
            }
            if self.tabs[i].scene.selected_handles_in_order().is_empty() {
                return self.start_ole_selection(i, "OLEOPEN");
            }
            let Some(handle) = self.selected_ole_handles(i).into_iter().find(|&h| {
                matches!(
                    self.tabs[i].scene.session.document.get_entity(h),
                    Some(EntityType::Ole2Frame(ole))
                        if crate::io::ole_embed::has_extractable_ole_file(ole)
                )
            }) else {
                self.command_line.push_error(
                    crate::t!("OLEOPEN: no embedded OLE document selected.").as_ref(),
                );
                return Task::none();
            };
            self.ask_open_ole_package(i, handle)
                .unwrap_or_else(Task::none)
        }
    }

    fn run_ole_to_table(&mut self, i: usize, rest: &str) -> Task<Message> {
        if self.tabs[i].scene.selected_handles_in_order().is_empty() {
            return self.start_ole_selection(i, "OLETOTABLE");
        }
        let ole_handles = self.selected_ole_handles(i);
        if ole_handles.is_empty() {
            self.command_line
                .push_error(crate::t!("OLETOTABLE: no OLE object selected.").as_ref());
            return Task::none();
        }
        let erase_source = match rest.trim().to_ascii_uppercase().as_str() {
            "" => {
                let prompt = crate::tr!("ole-props", "erase-source");
                let flow: crate::command::PromptFlow = Box::new(move |answers| {
                    let mut q = crate::command::PromptAnswers::new(answers);
                    match q.yes_no(prompt.clone(), true) {
                        Ok(true) => crate::command::PromptStep::Run("OLETOTABLE YES".into()),
                        Ok(false) => crate::command::PromptStep::Run("OLETOTABLE NO".into()),
                        Err(step) => step,
                    }
                });
                use crate::command::CadCommand as _;
                let c = crate::command::ScriptPromptCommand::new("OLETOTABLE", flow);
                self.command_line.push_info(&c.prompt());
                self.command_line.set_step_options(c.options());
                self.tabs[i].active_cmd = Some(Box::new(c));
                return Task::none();
            }
            "YES" | "Y" => true,
            "NO" | "N" => false,
            _ => {
                self.command_line
                    .push_error(crate::t!("OLETOTABLE: expected YES or NO.").as_ref());
                return Task::none();
            }
        };
        let mut extracted_tables = Vec::new();
        for handle in ole_handles {
            let Some(EntityType::Ole2Frame(ole)) =
                self.tabs[i].scene.session.document.get_entity(handle)
            else {
                continue;
            };
            let Some(file) = crate::io::ole_embed::extract_ole_file(ole) else {
                self.command_line.push_error(
                    crate::t!("OLETOTABLE: the selected OLE object contains no extractable document.").as_ref(),
                );
                continue;
            };
            match extract_ole_table(&file) {
                Ok(extracted) => {
                    let (frame_min, frame_width, frame_height) = ole2frame::frame_box(ole);
                    let top_left = document::Vector3::new(
                        frame_min.x,
                        frame_min.y + frame_height,
                        frame_min.z,
                    );
                    extracted_tables.push((
                        handle,
                        extracted,
                        top_left,
                        frame_width,
                        ole.common.layer.clone(),
                        ole.common.owner_handle,
                    ));
                }
                Err(error) => {
                    self.command_line
                        .push_error(&format!("OLETOTABLE ({}): {error}", file.file.name));
                }
            }
        }
        if extracted_tables.is_empty() {
            return Task::none();
        }
        self.push_undo_snapshot(i, "OLETOTABLE");
        let mut created = Vec::with_capacity(extracted_tables.len());
        let mut converted_ole_handles = Vec::with_capacity(extracted_tables.len());
        for (source_handle, extracted, top_left, frame_width, layer, owner_handle) in
            extracted_tables
        {
            let mut table = crate::app::annotation_data::pasted_table(
                &self.tabs[i].scene.session.document,
                &extracted.rows,
            );
            table.insertion_point = top_left;
            table.common.layer = layer;
            if !owner_handle.is_null() {
                table.common.owner_handle = owner_handle;
            }
            for merge in &extracted.merges {
                if merge.bottom_row < table.rows.len()
                    && merge.right_col < table.columns.len()
                    && (merge.bottom_row > merge.top_row || merge.right_col > merge.left_col)
                {
                    table.merge_cells(*merge);
                }
            }
            let total_col_twips: f64 = extracted.col_twips.iter().copied().filter(|w| *w > 0.0).sum();
            let used_twips_scaling = extracted.col_twips.len() == table.columns.len()
                && !table.columns.is_empty()
                && total_col_twips > 1e-6
                && frame_width > 1e-6;
            if used_twips_scaling {
                let ncols = table.columns.len() as f64;
                let fallback_twip = total_col_twips / ncols;
                let raw_twips: Vec<f64> = extracted
                    .col_twips
                    .iter()
                    .map(|&tw| if tw > 0.0 { tw } else { fallback_twip })
                    .collect();
                let norm_total: f64 = raw_twips.iter().sum();
                let units_per_twip = frame_width / norm_total;
                for (col, tw) in table.columns.iter_mut().zip(raw_twips) {
                    col.width = tw * units_per_twip;
                }
                if extracted.row_twips.len() == table.rows.len() {
                    for (row, &tw_h) in table.rows.iter_mut().zip(&extracted.row_twips) {
                        row.height = if tw_h > 0.0 {
                            (tw_h * units_per_twip).max(1e-3)
                        } else {
                            1e-3
                        };
                    }
                }
                let raw_units_per_twip = frame_width / total_col_twips;
                {
                    use document::entities::table::CellStylePropertyFlags as P;
                    for (ri, row) in table.rows.iter_mut().enumerate() {
                        for (ci, cell) in row.cells.iter_mut().enumerate() {
                            let text_twips = extracted
                                .cell_text_twips
                                .get(ri)
                                .and_then(|r| r.get(ci))
                                .copied()
                                .flatten()
                                .unwrap_or(200.0);
                            let cad_text_h = (text_twips * 0.72 * raw_units_per_twip).max(1e-3);
                            let h_margin = (cad_text_h * 0.25).max(1e-3);
                            let v_margin = (cad_text_h * 0.20).max(1e-3);
                            let alignment = extracted
                                .cell_alignments
                                .get(ri)
                                .and_then(|r| r.get(ci))
                                .copied()
                                .flatten();
                            let rotation = extracted
                                .cell_rotations_rad
                                .get(ri)
                                .and_then(|r| r.get(ci))
                                .copied()
                                .flatten();

                            let mut style = cell.style.clone().unwrap_or_default();
                            style.text_height = cad_text_h;
                            style.margin_left = h_margin;
                            style.margin_right = h_margin;
                            style.margin_top = v_margin;
                            style.margin_bottom = v_margin;
                            style.property_flags.insert(
                                P::TEXT_HEIGHT
                                    | P::MARGIN_LEFT
                                    | P::MARGIN_RIGHT
                                    | P::MARGIN_TOP
                                    | P::MARGIN_BOTTOM,
                            );
                            if let Some(a) = alignment {
                                style.alignment = a;
                                style.property_flags.insert(P::ALIGNMENT);
                            }
                            if let Some(rot) = rotation {
                                style.rotation = rot;
                                style.property_flags.insert(P::ROTATION);
                            }
                            cell.style = Some(style);

                            for content in &mut cell.contents {
                                content.text_height = cad_text_h;
                                content.format_property_flags |= P::TEXT_HEIGHT.bits() as i32;
                                if let Some(a) = alignment {
                                    content.alignment = a;
                                    content.format_property_flags |= P::ALIGNMENT.bits() as i32;
                                }
                                if let Some(rot) = rotation {
                                    content.rotation = rot;
                                    content.format_property_flags |= P::ROTATION.bits() as i32;
                                }
                            }
                        }
                    }
                }
                let default_h = (200.0 * 0.72 * raw_units_per_twip).max(1e-3);
                let legacy = table
                    .legacy_style_override
                    .get_or_insert_with(Default::default);
                legacy.horizontal_cell_margin = Some(default_h * 0.25);
                legacy.vertical_cell_margin = Some(default_h * 0.20);
                crate::entities::table::settle_table(
                    &mut table,
                    &self.tabs[i].scene.session.document,
                );
            } else {
                let current_total: f64 = table.columns.iter().map(|c| c.width).sum();
                if extracted.col_twips.len() == table.columns.len()
                    && !table.columns.is_empty()
                    && total_col_twips > 1e-6
                    && current_total > 1e-6
                {
                    for (col, tw) in table.columns.iter_mut().zip(&extracted.col_twips) {
                        if *tw > 0.0 {
                            col.width = (*tw / total_col_twips) * current_total;
                        }
                    }
                }
                if extracted.row_twips.len() == table.rows.len()
                    && total_col_twips > 1e-6
                    && current_total > 1e-6
                {
                    for (row, tw_h) in table.rows.iter_mut().zip(&extracted.row_twips) {
                        if *tw_h > 0.0 {
                            let min_h = (*tw_h / total_col_twips) * current_total;
                            row.height = row.height.max(min_h);
                        }
                    }
                }
                crate::entities::table::settle_table(
                    &mut table,
                    &self.tabs[i].scene.session.document,
                );
                if frame_width > 1e-6 {
                    let total_width: f64 = table.columns.iter().map(|col| col.width).sum();
                    if total_width > 1e-6 {
                        let factor = frame_width / total_width;
                        if (factor - 1.0).abs() > 1e-9 {
                            let tx = crate::entities::transform::EntityTransform::Scale {
                                center: glam::DVec3::new(top_left.x, top_left.y, top_left.z),
                                factor,
                            };
                            if let Some(prepared) = crate::entities::table::scaling::prepare(
                                &table,
                                &self.tabs[i].scene.session.document,
                                &tx,
                            ) {
                                table = prepared;
                            }
                            use crate::entities::traits::Transformable as _;
                            table.apply_transform(&tx);
                        }
                        crate::entities::table::settle_table(
                            &mut table,
                            &self.tabs[i].scene.session.document,
                        );
                    }
                }
            }
            let handle = self.tabs[i].scene.add_entity(EntityType::Table(Box::new(table)));
            created.push(handle);
            converted_ole_handles.push(source_handle);
        }
        if erase_source && !converted_ole_handles.is_empty() {
            self.tabs[i].scene.erase_entities(&converted_ole_handles);
        }
        {
            let sel = &mut self.tabs[i].scene.session.selection_set.selected;
            sel.clear();
            sel.extend(created.iter().copied());
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(
            crate::tf!("OLETOTABLE: created {} table(s).", created.len()).as_ref(),
        );
        Task::none()
    }

    fn run_ole_export(&mut self, i: usize, rest: &str) -> Task<Message> {
        use crate::io::ole_embed::{
            embedded_picture, extract_ole_file, EmbeddedFileKind, ExtractedOleFile,
        };
        if self.tabs[i].scene.selected_handles_in_order().is_empty() {
            return self.start_ole_selection(i, "OLEEXPORT");
        }
        let Some(extracted) = self.selected_ole_handles(i).into_iter().find_map(|h| {
            let Some(EntityType::Ole2Frame(ole)) = self.tabs[i].scene.session.document.get_entity(h)
            else {
                return None;
            };
            let picture = || {
                let kind = EmbeddedFileKind::Package;
                embedded_picture(ole).map(|file| ExtractedOleFile { file, kind })
            };
            extract_ole_file(ole).or_else(picture)
        }) else {
            self.command_line.push_error(
                crate::t!("OLEEXPORT: no embedded OLE file selected.").as_ref(),
            );
            return Task::none();
        };
        let csv_bytes = extract_ole_table_rows(&extracted)
            .ok()
            .map(|rows| crate::app::annotation_data::rows_to_csv(&rows).into_bytes());
        let direct_path = rest.trim().trim_matches('"');
        if !direct_path.is_empty() {
            self.on_ole_export_save(
                extracted.file.bytes,
                csv_bytes,
                std::path::PathBuf::from(direct_path),
            );
            return Task::none();
        }
        let native_name = extracted.file.name;
        let native_ext = std::path::Path::new(&native_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        let native_bytes = extracted.file.bytes;
        Task::perform(
            async move {
                let mut dialog = crate::sys::file_dialog()
                    .set_title("OLEEXPORT")
                    .set_file_name(&native_name);
                if let Some(ext) = native_ext.as_deref().filter(|e| !e.is_empty()) {
                    dialog = dialog.add_filter(ext.to_ascii_uppercase(), &[ext]);
                }
                if csv_bytes.is_some() {
                    dialog = dialog.add_filter(crate::t!("CSV").as_ref(), &["csv"]);
                }
                let path = dialog
                    .add_filter(crate::t!("All Files").as_ref(), &["*"])
                    .save_file()
                    .await
                    .map(|h| crate::sys::handle_path(&h));
                (native_bytes, csv_bytes, path)
            },
            |(native_bytes, csv_bytes, path)| {
                Message::FileImport(FileImportMsg::OleExportSave(native_bytes, csv_bytes, path))
            },
        )
    }

    pub(in crate::app) fn on_ole_export_save(
        &mut self,
        native_bytes: Vec<u8>,
        csv_bytes: Option<Vec<u8>>,
        path: std::path::PathBuf,
    ) {
        let want_csv = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
        let bytes = match (want_csv, csv_bytes.as_deref()) {
            (true, Some(csv)) => csv,
            _ => native_bytes.as_slice(),
        };
        let fname = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        #[cfg(target_arch = "wasm32")]
        let written: Result<(), String> = {
            crate::sys::download_bytes(&fname, bytes);
            Ok(())
        };
        #[cfg(not(target_arch = "wasm32"))]
        let written = std::fs::write(&path, bytes).map_err(|e| e.to_string());
        match written {
            Ok(()) => self.command_line.push_output(
                crate::tf!("OLEEXPORT: wrote \"{fname}\".").as_ref(),
            ),
            Err(e) => self
                .command_line
                .push_error(crate::tf!("OLEEXPORT: write failed: {e}").as_ref()),
        }
    }

    fn ole_variable(&self, i: usize, name: &str) -> String {
        let document = &self.tabs[i].scene.session.document;
        match name {
            "OLEHIDE" => self.prefs.ole_hide.to_string(),
            "OLEQUALITY" => self.prefs.ole_quality.to_string(),
            "OLESTARTUP" => i16::from(document.header.ole_startup).to_string(),
            "OLEFRAME" => ole2frame::frame_mode(document).to_string(),
            _ => crate::entities::prompt_values::decimal(ms_ole_scale(document)),
        }
    }

    /// Shows the prompt, or takes `value`: a refused value says why and asks
    /// again, except a negative MSOLESCALE, which ends the command.
    fn set_ole_variable(&mut self, i: usize, name: &str, value: Option<&str>) -> Task<Message> {
        let ask = |app: &mut Self| {
            let current = app.ole_variable(i, name);
            app.command_line
                .push_output(&crate::ui::command_line::value_prompt(name, &current));
            app.pending.pending_setvar = Some(name.to_string());
        };
        let Some(value) = value else {
            ask(self);
            return Task::none();
        };
        if name == "MSOLESCALE" {
            // This path reads the typed text itself, not through SETVAR's
            // reader: arithmetic works here too (`=1/2`).
            let scale = crate::entities::entry::parse_entry(
                value,
                crate::entities::entry::EntryKind::Scalar,
            );
            match scale {
                Ok(scale) if scale >= 0.0 && scale.is_finite() => {
                    let document = &mut self.tabs[i].scene.session.document;
                    if (ms_ole_scale(document) - scale).abs() > 0.0 {
                        crate::io::set_drawing_variable(document, "MSOLESCALE", &scale.to_string());
                        self.tabs[i].dirty = true;
                    }
                }
                Ok(_) => {
                    self.command_line
                        .push_rejection("Cannot set MSOLESCALE to that value.");
                    self.command_line.push_output("*Invalid*");
                }
                Err(_) => {
                    self.command_line
                        .push_rejection("Requires numeric distance or two points.");
                    ask(self);
                }
            }
            return Task::none();
        }
        let Some((min, max, message)) = integer_range(name) else {
            return Task::none();
        };
        let Some(v) = value
            .parse::<i16>()
            .ok()
            .filter(|v| (min..=max).contains(v))
        else {
            self.command_line.push_rejection(message);
            ask(self);
            return Task::none();
        };
        match name {
            "OLEHIDE" => {
                if v != self.prefs.ole_hide {
                    self.prefs.ole_hide = v;
                    self.sync_display_options();
                    for tab in &mut self.tabs {
                        tab.scene.bump_geometry();
                    }
                    self.save_config();
                }
            }
            "OLEQUALITY" => {
                if v != self.prefs.ole_quality {
                    self.prefs.ole_quality = v.clamp(0, 3);
                    self.save_config();
                }
            }
            "OLESTARTUP" => {
                self.tabs[i].scene.session.document.header.ole_startup = v == 1;
                self.tabs[i].dirty = true;
            }
            _ => {
                let document = &mut self.tabs[i].scene.session.document;
                if ole2frame::frame_mode(document) != v {
                    crate::io::set_drawing_variable(document, "OLEFRAME", &v.to_string());
                    self.tabs[i].scene.bump_geometry();
                    self.tabs[i].dirty = true;
                }
            }
        }
        Task::none()
    }

    /// An OLE object placed now is at 100 % of the size it is given and takes
    /// OLEQUALITY (automatic: high graphics for a picture).
    pub(in crate::app) fn ole_frame_placed(&mut self, i: usize, handle: Handle) {
        let tab = &mut self.tabs[i];
        if let Some(EntityType::Ole2Frame(ole)) =
            tab.scene.session.document.get_entity_mut(handle)
        {
            ole.lock_aspect = self.prefs.ole_quality.min(2) as u8;
            let (_, w, h) = ole2frame::frame_box(ole);
            let state = FrameState {
                base: Some((w, h)),
                lock_aspect: true,
            };
            tab.ole_frames.insert(handle.value(), state);
        }
    }

    /// Width, Height and the scale rows of OLE objects. The upper-left corner
    /// stays; with the aspect locked the other side follows. An object read
    /// from a file takes the size it is first given as its 100 %.
    pub(in crate::app) fn resize_ole_frames(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &str,
        value: &str,
    ) {
        let Some(v) = ole2frame::read_size_property(field, value) else {
            return;
        };
        let handles: Vec<Handle> = handles
            .iter()
            .copied()
            .filter(|h| {
                matches!(
                    self.tabs[i].scene.session.document.get_entity(*h),
                    Some(EntityType::Ole2Frame(_))
                )
            })
            .collect();
        self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
            let state = app.tabs[i]
                .ole_frames
                .get(&handle.value())
                .copied()
                .unwrap_or_default();
            let Some(EntityType::Ole2Frame(ole)) =
                app.tabs[i].scene.session.document.get_entity_mut(handle)
            else {
                return;
            };
            let (_, w, h) = ole2frame::frame_box(ole);
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let base = state.base.unwrap_or((w, h));
            let follow = |side: f64, from: f64, to: f64| {
                if state.lock_aspect {
                    side * to / from
                } else {
                    side
                }
            };
            let (nw, nh) = match field {
                "ole_width" => (v, follow(h, w, v)),
                "ole_height" => (follow(w, h, v), v),
                "ole_scale_width" => {
                    let nw = base.0 * v / 100.0;
                    (nw, follow(h, w, nw))
                }
                _ => {
                    let nh = base.1 * v / 100.0;
                    (follow(w, h, nh), nh)
                }
            };
            ole2frame::set_size(ole, nw, nh);
            let base = state.base.unwrap_or(if field.starts_with("ole_scale") {
                (w, h)
            } else {
                (nw, nh)
            });
            app.tabs[i].ole_frames.insert(
                handle.value(),
                FrameState {
                    base: Some(base),
                    ..state
                },
            );
        });
    }

    /// The Lock aspect row: kept with the open drawing, as the reference keeps it.
    pub(in crate::app) fn set_ole_lock_aspect(&mut self, i: usize, value: &str) {
        let on = value == crate::t!("Yes").as_ref() || value.eq_ignore_ascii_case("yes");
        for handle in self.property_target_handles(i) {
            if matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(EntityType::Ole2Frame(_))
            ) {
                self.tabs[i]
                    .ole_frames
                    .entry(handle.value())
                    .or_default()
                    .lock_aspect = on;
            }
        }
        self.refresh_properties();
    }

    /// The scale and lock rows the open drawing keeps for an OLE object.
    pub(in crate::app) fn fill_ole_rows(
        &self,
        i: usize,
        handle: Handle,
        ole: &document::entities::Ole2Frame,
        sections: &mut [crate::scene::model::object::PropSection],
    ) {
        use crate::scene::model::object::PropValue;
        let state = self.tabs[i]
            .ole_frames
            .get(&handle.value())
            .copied()
            .unwrap_or_default();
        let (_, w, h) = ole2frame::frame_box(ole);
        let scale = |size: f64, base: Option<f64>| match base {
            Some(base) if base > 0.0 => {
                crate::entities::underlay::plain_number(size / base * 100.0)
            }
            _ => "0".to_string(),
        };
        for prop in sections.iter_mut().flat_map(|s| s.props.iter_mut()) {
            match prop.field {
                "ole_scale_width" => {
                    prop.value = PropValue::EditText(scale(w, state.base.map(|b| b.0)))
                }
                "ole_scale_height" => {
                    prop.value = PropValue::EditText(scale(h, state.base.map(|b| b.1)))
                }
                "ole_lock_aspect" => {
                    if let PropValue::Choice { selected, .. } = &mut prop.value {
                        *selected = if state.lock_aspect {
                            crate::t!("Yes")
                        } else {
                            crate::t!("No")
                        }
                        .into_owned();
                    }
                }
                _ => {}
            }
        }
    }
}

/// MSOLESCALE of the drawing (1 when not set).
fn ms_ole_scale(document: &document::Document) -> f64 {
    crate::io::drawing_variable(document, "MSOLESCALE")
        .and_then(|value| value.trim().parse::<f64>().ok())
        .unwrap_or(1.0)
}

#[derive(Debug, Clone)]
pub(crate) struct ExtractedTable {
    pub(crate) rows: Vec<Vec<String>>,
    pub(crate) merges: Vec<document::entities::table::CellRange>,
    pub(crate) col_twips: Vec<f64>,
    pub(crate) row_twips: Vec<f64>,
    pub(crate) cell_text_twips: Vec<Vec<Option<f64>>>,
    pub(crate) cell_alignments: Vec<Vec<Option<i32>>>,
    pub(crate) cell_rotations_rad: Vec<Vec<Option<f64>>>,
}

fn trim_optional_grid<T: Copy>(
    mut grid: Vec<Vec<Option<T>>>,
    keep_rows: usize,
    keep_cols: usize,
) -> Vec<Vec<Option<T>>> {
    if grid.is_empty() {
        return grid;
    }
    grid.truncate(keep_rows);
    for row in &mut grid {
        if row.len() > keep_cols {
            row.truncate(keep_cols);
        } else if row.len() < keep_cols {
            row.resize(keep_cols, None);
        }
    }
    grid
}

/// Trim trailing empty rows and trailing empty columns from a 2D table grid,
/// preserving rows and columns spanned by active merged regions.
fn trim_extracted_table(
    mut rows: Vec<Vec<String>>,
    mut merges: Vec<document::entities::table::CellRange>,
    mut col_twips: Vec<f64>,
    mut row_twips: Vec<f64>,
    cell_text_twips: Vec<Vec<Option<f64>>>,
    cell_alignments: Vec<Vec<Option<i32>>>,
    cell_rotations_rad: Vec<Vec<Option<f64>>>,
) -> ExtractedTable {
    let last_text_row = rows
        .iter()
        .rposition(|row| row.iter().any(|c| !c.trim().is_empty()));
    let Some(last_text_row) = last_text_row else {
        return ExtractedTable {
            rows: Vec::new(),
            merges: Vec::new(),
            col_twips: Vec::new(),
            row_twips: Vec::new(),
            cell_text_twips: Vec::new(),
            cell_alignments: Vec::new(),
            cell_rotations_rad: Vec::new(),
        };
    };
    let last_merged_row = merges
        .iter()
        .filter(|m| m.top_row <= last_text_row)
        .map(|m| m.bottom_row)
        .max()
        .unwrap_or(0);
    let keep_rows = (last_text_row + 1).max(last_merged_row + 1).min(rows.len());
    rows.truncate(keep_rows);
    if row_twips.len() > keep_rows {
        row_twips.truncate(keep_rows);
    }

    let max_non_empty_col = rows
        .iter()
        .filter_map(|row| row.iter().rposition(|c| !c.trim().is_empty()).map(|p| p + 1))
        .max()
        .unwrap_or(0);
    if max_non_empty_col == 0 {
        return ExtractedTable {
            rows: Vec::new(),
            merges: Vec::new(),
            col_twips: Vec::new(),
            row_twips: Vec::new(),
            cell_text_twips: Vec::new(),
            cell_alignments: Vec::new(),
            cell_rotations_rad: Vec::new(),
        };
    }
    let max_merged_col = merges
        .iter()
        .filter(|m| m.top_row < keep_rows && m.left_col < max_non_empty_col)
        .map(|m| m.right_col + 1)
        .max()
        .unwrap_or(0);
    let keep_cols = max_non_empty_col.max(max_merged_col);
    for row in &mut rows {
        if row.len() > keep_cols {
            row.truncate(keep_cols);
        } else if row.len() < keep_cols {
            row.resize(keep_cols, String::new());
        }
    }
    if col_twips.len() > keep_cols {
        col_twips.truncate(keep_cols);
    }
    merges.retain(|m| {
        m.bottom_row < keep_rows
            && m.right_col < keep_cols
            && (m.bottom_row > m.top_row || m.right_col > m.left_col)
    });
    ExtractedTable {
        rows,
        merges,
        col_twips,
        row_twips,
        cell_text_twips: trim_optional_grid(cell_text_twips, keep_rows, keep_cols),
        cell_alignments: trim_optional_grid(cell_alignments, keep_rows, keep_cols),
        cell_rotations_rad: trim_optional_grid(cell_rotations_rad, keep_rows, keep_cols),
    }
}

fn trim_empty_edges(rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    trim_extracted_table(
        rows,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .rows
}

fn format_calamine_cell(cell: &calamine::Data) -> String {
    match cell {
        calamine::Data::Empty => String::new(),
        calamine::Data::Float(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e15 => {
            format!("{:.0}", f)
        }
        other => other.to_string(),
    }
}

fn extract_spreadsheet_table(bytes: &[u8]) -> Result<ExtractedTable, String> {
    use calamine::{open_workbook_auto_from_rs, Reader, Sheets};
    use document::entities::table::CellRange;
    let mut workbook = open_workbook_auto_from_rs(std::io::Cursor::new(bytes))
        .map_err(|error| error.to_string())?;
    let sheets = workbook.sheet_names();
    if sheets.is_empty() {
        return Err(crate::t!("The spreadsheet contains no worksheets.").into_owned());
    }
    for name in &sheets {
        if let Ok(range) = workbook.worksheet_range(name) {
            let raw: Vec<Vec<String>> = range
                .rows()
                .map(|row| row.iter().map(format_calamine_cell).collect())
                .collect();
            let raw_merges = match &mut workbook {
                Sheets::Xlsx(x) => x.merge_cells_by_sheet_name(name).unwrap_or_default(),
                Sheets::Xls(x) => x.merge_cells_by_sheet_name(name).unwrap_or_default(),
                _ => Vec::new(),
            };
            let merges: Vec<CellRange> = if let Some((start_row, start_col)) = range.start() {
                raw_merges
                    .into_iter()
                    .filter_map(|dim| {
                        let r0 = dim.start.0.checked_sub(start_row)? as usize;
                        let c0 = dim.start.1.checked_sub(start_col)? as usize;
                        let r1 = dim.end.0.checked_sub(start_row)? as usize;
                        let c1 = dim.end.1.checked_sub(start_col)? as usize;
                        (r1 > r0 || c1 > c0).then(|| CellRange::new(r0, c0, r1, c1))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let extracted = trim_extracted_table(
                raw,
                merges,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
            if !extracted.rows.is_empty() {
                return Ok(extracted);
            }
        }
    }
    Err(crate::t!("The embedded spreadsheet contains no data.").into_owned())
}

fn attr_str<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value())
}

fn attr_f64(node: roxmltree::Node<'_, '_>, name: &str) -> Option<f64> {
    attr_str(node, name)?.trim().parse::<f64>().ok()
}

fn attr_usize(node: roxmltree::Node<'_, '_>, name: &str) -> Option<usize> {
    attr_str(node, name)?.trim().parse::<usize>().ok()
}

#[derive(Default)]
struct DocxStyles {
    doc_default_sz: Option<f64>,
    style_sz: std::collections::HashMap<String, f64>,
    style_jc: std::collections::HashMap<String, String>,
    style_based_on: std::collections::HashMap<String, String>,
}

impl DocxStyles {
    fn parse(xml: &str) -> Self {
        let Ok(doc) = roxmltree::Document::parse(xml) else {
            return Self::default();
        };
        let mut out = Self::default();
        let Some(root) = doc
            .root()
            .children()
            .find(|n| n.tag_name().name() == "styles")
        else {
            return out;
        };
        if let Some(doc_defaults) = root
            .children()
            .find(|n| n.tag_name().name() == "docDefaults")
        {
            out.doc_default_sz = doc_defaults
                .children()
                .find(|n| n.tag_name().name() == "rPrDefault")
                .and_then(|d| d.children().find(|n| n.tag_name().name() == "rPr"))
                .and_then(|rpr| rpr.children().find(|n| n.tag_name().name() == "sz"))
                .and_then(|sz| attr_f64(sz, "val"))
                .filter(|v| *v > 0.0);
        }
        let mut default_para_sz: Option<f64> = None;
        for style in root.children().filter(|n| n.tag_name().name() == "style") {
            let Some(style_id) = attr_str(style, "styleId").map(str::to_owned) else {
                continue;
            };
            if let Some(based_on) = style
                .children()
                .find(|n| n.tag_name().name() == "basedOn")
                .and_then(|n| attr_str(n, "val"))
            {
                out.style_based_on
                    .insert(style_id.clone(), based_on.to_owned());
            }
            if let Some(sz) = style
                .children()
                .find(|n| n.tag_name().name() == "rPr")
                .and_then(|rpr| rpr.children().find(|n| n.tag_name().name() == "sz"))
                .and_then(|s| attr_f64(s, "val"))
                .filter(|v| *v > 0.0)
            {
                if attr_str(style, "type") == Some("paragraph")
                    && attr_str(style, "default") == Some("1")
                {
                    default_para_sz = default_para_sz.or(Some(sz));
                }
                out.style_sz.insert(style_id.clone(), sz);
            }
            if let Some(jc) = style
                .children()
                .find(|n| n.tag_name().name() == "pPr")
                .and_then(|ppr| ppr.children().find(|n| n.tag_name().name() == "jc"))
                .and_then(|j| attr_str(j, "val"))
            {
                out.style_jc.insert(style_id, jc.to_owned());
            }
        }
        if out.doc_default_sz.is_none() {
            out.doc_default_sz = default_para_sz;
        }
        out
    }

    fn resolve_sz(&self, style_id: &str) -> Option<f64> {
        let mut cur = Some(style_id);
        for _ in 0..16 {
            let id = cur?;
            if let Some(&sz) = self.style_sz.get(id) {
                return Some(sz);
            }
            cur = self.style_based_on.get(id).map(String::as_str);
        }
        None
    }

    fn resolve_jc(&self, style_id: &str) -> Option<&str> {
        let mut cur = Some(style_id);
        for _ in 0..16 {
            let id = cur?;
            if let Some(jc) = self.style_jc.get(id) {
                return Some(jc.as_str());
            }
            cur = self.style_based_on.get(id).map(String::as_str);
        }
        None
    }
}

struct WordCellInfo {
    text: String,
    text_twips: Option<f64>,
    alignment: Option<i32>,
    rotation_rad: Option<f64>,
}

fn map_word_alignment(v_align: &str, h_align: &str) -> i32 {
    let v_offset = match v_align {
        "center" => 3,
        "bottom" => 6,
        _ => 0,
    };
    let h_code = match h_align {
        "center" => 2,
        "right" | "end" => 3,
        _ => 1,
    };
    v_offset + h_code
}

fn collect_word_cell_info(
    cell: roxmltree::Node<'_, '_>,
    styles: &DocxStyles,
    tbl_style_id: Option<&str>,
) -> WordCellInfo {
    let tc_pr = cell.children().find(|n| n.tag_name().name() == "tcPr");
    let v_align = tc_pr
        .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "vAlign"))
        .and_then(|v| attr_str(v, "val"))
        .unwrap_or("top");
    let rotation_rad = tc_pr
        .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "textDirection"))
        .and_then(|d| attr_str(d, "val"))
        .and_then(|dir| match dir {
            "btLr" => Some(std::f64::consts::FRAC_PI_2),
            "tbRl" => Some(-std::f64::consts::FRAC_PI_2),
            _ => None,
        });

    let mut paragraphs = Vec::new();
    let mut sz_weighted_sum = 0.0_f64;
    let mut sz_char_weight = 0.0_f64;
    let mut first_non_empty_jc: Option<String> = None;
    let mut first_jc: Option<String> = None;
    let mut first_non_empty_fallback_sz: Option<f64> = None;
    let mut first_fallback_sz: Option<f64> = None;

    for node in cell.descendants() {
        if node.tag_name().name() == "p"
            && !node
                .ancestors()
                .skip(1)
                .take_while(|a| *a != cell)
                .any(|a| a.tag_name().name() == "tbl" || a.tag_name().name() == "p")
        {
            let p_pr = node.children().find(|n| n.tag_name().name() == "pPr");
            let p_style = p_pr
                .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "pStyle"))
                .and_then(|s| attr_str(s, "val"));
            let p_jc = p_pr
                .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "jc"))
                .and_then(|j| attr_str(j, "val"))
                .or_else(|| p_style.and_then(|id| styles.resolve_jc(id)))
                .unwrap_or("left");
            if first_jc.is_none() {
                first_jc = Some(p_jc.to_owned());
            }
            let p_rpr_sz = p_pr
                .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "rPr"))
                .and_then(|rpr| rpr.children().find(|n| n.tag_name().name() == "sz"))
                .and_then(|s| attr_f64(s, "val"))
                .filter(|v| *v > 0.0);
            let para_fallback_sz = p_rpr_sz
                .or_else(|| p_style.and_then(|id| styles.resolve_sz(id)))
                .or_else(|| tbl_style_id.and_then(|id| styles.resolve_sz(id)))
                .or(styles.doc_default_sz)
                .unwrap_or(20.0);
            if first_fallback_sz.is_none() {
                first_fallback_sz = Some(para_fallback_sz);
            }

            let mut text = String::new();
            for child in node.descendants() {
                if child
                    .ancestors()
                    .skip(1)
                    .take_while(|a| *a != node)
                    .any(|a| a.tag_name().name() == "tbl" || a.tag_name().name() == "p")
                {
                    continue;
                }
                match child.tag_name().name() {
                    "t" => {
                        if let Some(t) = child.text() {
                            text.push_str(t);
                            let chars = t.chars().filter(|c| !c.is_whitespace()).count();
                            if chars > 0 {
                                let r_pr = child
                                    .ancestors()
                                    .take_while(|a| *a != node)
                                    .find(|a| a.tag_name().name() == "r")
                                    .and_then(|r| {
                                        r.children().find(|n| n.tag_name().name() == "rPr")
                                    });
                                let run_sz = r_pr
                                    .and_then(|pr| {
                                        pr.children().find(|n| n.tag_name().name() == "sz")
                                    })
                                    .and_then(|s| attr_f64(s, "val"))
                                    .filter(|v| *v > 0.0)
                                    .or_else(|| {
                                        r_pr.and_then(|pr| {
                                            pr.children().find(|n| n.tag_name().name() == "rStyle")
                                        })
                                        .and_then(|s| attr_str(s, "val"))
                                        .and_then(|id| styles.resolve_sz(id))
                                    })
                                    .unwrap_or(para_fallback_sz);
                                sz_weighted_sum += run_sz * chars as f64;
                                sz_char_weight += chars as f64;
                            }
                        }
                    }
                    "tab" => text.push('\t'),
                    "br" => text.push('\n'),
                    _ => {}
                }
            }
            if !text.trim().is_empty() {
                if first_non_empty_jc.is_none() {
                    first_non_empty_jc = Some(p_jc.to_owned());
                }
                if first_non_empty_fallback_sz.is_none() {
                    first_non_empty_fallback_sz = Some(para_fallback_sz);
                }
            }
            paragraphs.push(text);
        }
    }
    while paragraphs
        .last()
        .is_some_and(|p| p.trim().is_empty())
        && paragraphs.len() > 1
    {
        paragraphs.pop();
    }
    let resolved_sz = if sz_char_weight > 0.0 {
        sz_weighted_sum / sz_char_weight
    } else {
        first_non_empty_fallback_sz
            .or(first_fallback_sz)
            .or_else(|| tbl_style_id.and_then(|id| styles.resolve_sz(id)))
            .or(styles.doc_default_sz)
            .unwrap_or(20.0)
    };
    let h_align = first_non_empty_jc
        .as_deref()
        .or(first_jc.as_deref())
        .unwrap_or("left");
    WordCellInfo {
        text: paragraphs.join("\n"),
        text_twips: Some(resolved_sz * 10.0),
        alignment: Some(map_word_alignment(v_align, h_align)),
        rotation_rad,
    }
}

#[derive(Clone, Copy)]
struct ActiveVMerge {
    top_row: usize,
    bottom_row: usize,
    left_col: usize,
    right_col: usize,
}

fn close_active_vmerge(
    active: &mut [Option<ActiveVMerge>],
    col: usize,
    merges: &mut Vec<document::entities::table::CellRange>,
) {
    let Some(m) = active.get(col).copied().flatten() else {
        return;
    };
    for slot in active
        .iter_mut()
        .take(m.right_col + 1)
        .skip(m.left_col)
    {
        *slot = None;
    }
    if m.bottom_row > m.top_row || m.right_col > m.left_col {
        merges.push(document::entities::table::CellRange::new(
            m.top_row,
            m.left_col,
            m.bottom_row,
            m.right_col,
        ));
    }
}

fn parse_single_docx_table(tbl: roxmltree::Node<'_, '_>, styles: &DocxStyles) -> ExtractedTable {
    use document::entities::table::CellRange;
    let tbl_style_id = tbl
        .children()
        .find(|n| n.tag_name().name() == "tblPr")
        .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "tblStyle"))
        .and_then(|s| attr_str(s, "val"));
    let grid_twips: Vec<f64> = tbl
        .children()
        .find(|n| n.tag_name().name() == "tblGrid")
        .map(|grid| {
            grid.children()
                .filter(|n| n.tag_name().name() == "gridCol")
                .map(|col| attr_f64(col, "w").unwrap_or(0.0))
                .collect()
        })
        .unwrap_or_default();

    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cell_text_twips: Vec<Vec<Option<f64>>> = Vec::new();
    let mut cell_alignments: Vec<Vec<Option<i32>>> = Vec::new();
    let mut cell_rotations_rad: Vec<Vec<Option<f64>>> = Vec::new();
    let mut row_twips: Vec<f64> = Vec::new();
    let mut merges: Vec<CellRange> = Vec::new();
    let mut active_vmerges: Vec<Option<ActiveVMerge>> = Vec::new();

    for tr in tbl.children().filter(|n| n.tag_name().name() == "tr") {
        let row_idx = table_rows.len();
        let tr_pr = tr.children().find(|n| n.tag_name().name() == "trPr");
        let grid_before = tr_pr
            .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "gridBefore"))
            .and_then(|g| attr_usize(g, "val"))
            .unwrap_or(0);
        let tr_height = tr_pr
            .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "trHeight"))
            .and_then(|h| attr_f64(h, "val"))
            .unwrap_or(0.0);

        let mut row_cells: Vec<String> = vec![String::new(); grid_before];
        let mut row_text_twips: Vec<Option<f64>> = vec![None; grid_before];
        let mut row_alignments: Vec<Option<i32>> = vec![None; grid_before];
        let mut row_rotations: Vec<Option<f64>> = vec![None; grid_before];
        let mut col_idx = grid_before;

        for tc in tr.children().filter(|n| n.tag_name().name() == "tc") {
            let tc_pr = tc.children().find(|n| n.tag_name().name() == "tcPr");
            let grid_span = tc_pr
                .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "gridSpan"))
                .and_then(|g| attr_usize(g, "val"))
                .unwrap_or(1)
                .max(1);
            let vmerge = tc_pr
                .and_then(|pr| pr.children().find(|n| n.tag_name().name() == "vMerge"))
                .map(|vm| attr_str(vm, "val") == Some("restart"));
            let info = collect_word_cell_info(tc, styles, tbl_style_id);
            let right_col = col_idx + grid_span - 1;
            if active_vmerges.len() <= right_col {
                active_vmerges.resize(right_col + 1, None);
            }

            match vmerge {
                Some(true) => {
                    for c in col_idx..=right_col {
                        close_active_vmerge(&mut active_vmerges, c, &mut merges);
                    }
                    let active = ActiveVMerge {
                        top_row: row_idx,
                        bottom_row: row_idx,
                        left_col: col_idx,
                        right_col,
                    };
                    for slot in &mut active_vmerges[col_idx..=right_col] {
                        *slot = Some(active);
                    }
                    row_cells.push(info.text);
                    row_cells.resize(row_cells.len() + grid_span - 1, String::new());
                    row_text_twips.push(info.text_twips);
                    row_text_twips.resize(row_text_twips.len() + grid_span - 1, None);
                    row_alignments.push(info.alignment);
                    row_alignments.resize(row_alignments.len() + grid_span - 1, None);
                    row_rotations.push(info.rotation_rad);
                    row_rotations.resize(row_rotations.len() + grid_span - 1, None);
                }
                Some(false) => {
                    if let Some(m) = active_vmerges[col_idx].as_mut() {
                        let top_r = m.top_row;
                        let left_c = m.left_col;
                        let right_c = m.right_col.max(right_col);
                        let new_bottom = row_idx;
                        for slot in active_vmerges
                            .iter_mut()
                            .take(right_c + 1)
                            .skip(left_c)
                        {
                            *slot = Some(ActiveVMerge {
                                top_row: top_r,
                                bottom_row: new_bottom,
                                left_col: left_c,
                                right_col: right_c,
                            });
                        }
                        if !info.text.trim().is_empty() {
                            if let Some(anchor) =
                                table_rows.get_mut(top_r).and_then(|r| r.get_mut(left_c))
                            {
                                if anchor.trim().is_empty() {
                                    *anchor = info.text;
                                    if let Some(slot) = cell_text_twips
                                        .get_mut(top_r)
                                        .and_then(|r| r.get_mut(left_c))
                                    {
                                        *slot = info.text_twips;
                                    }
                                    if let Some(slot) = cell_alignments
                                        .get_mut(top_r)
                                        .and_then(|r| r.get_mut(left_c))
                                    {
                                        *slot = info.alignment;
                                    }
                                    if let Some(slot) = cell_rotations_rad
                                        .get_mut(top_r)
                                        .and_then(|r| r.get_mut(left_c))
                                    {
                                        *slot = info.rotation_rad;
                                    }
                                } else {
                                    anchor.push('\n');
                                    anchor.push_str(&info.text);
                                }
                            }
                        }
                        row_cells.resize(row_cells.len() + grid_span, String::new());
                        row_text_twips.resize(row_text_twips.len() + grid_span, None);
                        row_alignments.resize(row_alignments.len() + grid_span, None);
                        row_rotations.resize(row_rotations.len() + grid_span, None);
                    } else {
                        row_cells.push(info.text);
                        row_cells.resize(row_cells.len() + grid_span - 1, String::new());
                        row_text_twips.push(info.text_twips);
                        row_text_twips.resize(row_text_twips.len() + grid_span - 1, None);
                        row_alignments.push(info.alignment);
                        row_alignments.resize(row_alignments.len() + grid_span - 1, None);
                        row_rotations.push(info.rotation_rad);
                        row_rotations.resize(row_rotations.len() + grid_span - 1, None);
                        if grid_span > 1 {
                            merges.push(CellRange::new(row_idx, col_idx, row_idx, right_col));
                        }
                    }
                }
                None => {
                    for c in col_idx..=right_col {
                        close_active_vmerge(&mut active_vmerges, c, &mut merges);
                    }
                    row_cells.push(info.text);
                    row_cells.resize(row_cells.len() + grid_span - 1, String::new());
                    row_text_twips.push(info.text_twips);
                    row_text_twips.resize(row_text_twips.len() + grid_span - 1, None);
                    row_alignments.push(info.alignment);
                    row_alignments.resize(row_alignments.len() + grid_span - 1, None);
                    row_rotations.push(info.rotation_rad);
                    row_rotations.resize(row_rotations.len() + grid_span - 1, None);
                    if grid_span > 1 {
                        merges.push(CellRange::new(row_idx, col_idx, row_idx, right_col));
                    }
                }
            }
            col_idx += grid_span;
        }
        for c in col_idx..active_vmerges.len() {
            close_active_vmerge(&mut active_vmerges, c, &mut merges);
        }
        if !row_cells.is_empty() {
            table_rows.push(row_cells);
            cell_text_twips.push(row_text_twips);
            cell_alignments.push(row_alignments);
            cell_rotations_rad.push(row_rotations);
            row_twips.push(tr_height);
        }
    }
    for c in 0..active_vmerges.len() {
        close_active_vmerge(&mut active_vmerges, c, &mut merges);
    }

    trim_extracted_table(
        table_rows,
        merges,
        grid_twips,
        row_twips,
        cell_text_twips,
        cell_alignments,
        cell_rotations_rad,
    )
}

fn extract_docx_table(bytes: &[u8]) -> Result<ExtractedTable, String> {
    use document::entities::table::CellRange;
    use std::io::Read as _;
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let styles = if let Ok(mut styles_file) = archive.by_name("word/styles.xml") {
        let mut styles_xml = String::new();
        if styles_file.read_to_string(&mut styles_xml).is_ok() {
            DocxStyles::parse(&styles_xml)
        } else {
            DocxStyles::default()
        }
    } else {
        DocxStyles::default()
    };
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .map_err(|e| e.to_string())?
        .read_to_string(&mut xml)
        .map_err(|e| e.to_string())?;
    let doc = roxmltree::Document::parse(&xml).map_err(|e| e.to_string())?;
    let mut tables: Vec<ExtractedTable> = Vec::new();
    for tbl in doc.descendants().filter(|n| {
        n.tag_name().name() == "tbl"
            && !n
                .ancestors()
                .skip(1)
                .any(|a| a.tag_name().name() == "tbl")
    }) {
        let parsed = parse_single_docx_table(tbl, &styles);
        if !parsed.rows.is_empty() {
            tables.push(parsed);
        }
    }
    if tables.is_empty() {
        return Err(crate::t!("The embedded Word document contains no tables.").into_owned());
    }
    if tables.len() == 1 {
        return Ok(tables.remove(0));
    }

    let first_cols = tables[0].rows[0].len();
    let uniform_cols = tables.iter().all(|t| t.rows[0].len() == first_cols);
    let mut combined_rows = Vec::new();
    let mut combined_merges = Vec::new();
    let mut combined_row_twips = Vec::new();
    let mut combined_text_twips = Vec::new();
    let mut combined_alignments = Vec::new();
    let mut combined_rotations = Vec::new();
    for tbl in &tables {
        if !combined_rows.is_empty() {
            combined_rows.push(Vec::new());
            combined_row_twips.push(0.0);
            combined_text_twips.push(Vec::new());
            combined_alignments.push(Vec::new());
            combined_rotations.push(Vec::new());
        }
        let offset = combined_rows.len();
        combined_rows.extend(tbl.rows.iter().cloned());
        combined_row_twips.extend(tbl.row_twips.iter().copied());
        combined_text_twips.extend(tbl.cell_text_twips.iter().cloned());
        combined_alignments.extend(tbl.cell_alignments.iter().cloned());
        combined_rotations.extend(tbl.cell_rotations_rad.iter().cloned());
        for m in &tbl.merges {
            combined_merges.push(CellRange::new(
                m.top_row + offset,
                m.left_col,
                m.bottom_row + offset,
                m.right_col,
            ));
        }
    }
    let col_twips = if uniform_cols {
        tables[0].col_twips.clone()
    } else {
        Vec::new()
    };
    Ok(trim_extracted_table(
        combined_rows,
        combined_merges,
        col_twips,
        combined_row_twips,
        combined_text_twips,
        combined_alignments,
        combined_rotations,
    ))
}

/// Extract structured table data (cells, merged spans, and optional twip sizes)
/// from an embedded OLE file (Excel workbook, ODS, Word DOCX table, or CSV/TSV/TXT).
pub(crate) fn extract_ole_table(
    extracted: &crate::io::ole_embed::ExtractedOleFile,
) -> Result<ExtractedTable, String> {
    let ext = std::path::Path::new(&extracted.file.name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => extract_spreadsheet_table(&extracted.file.bytes),
        "docx" => extract_docx_table(&extracted.file.bytes),
        "csv" | "tsv" | "txt" => {
            let text = std::str::from_utf8(&extracted.file.bytes)
                .map(|s| s.strip_prefix('\u{FEFF}').unwrap_or(s).to_string())
                .unwrap_or_else(|_| String::from_utf8_lossy(&extracted.file.bytes).into_owned());
            let rows = trim_empty_edges(crate::app::commands::display::parse_csv_table(&text));
            if rows.is_empty() {
                Err(crate::t!("The embedded file contains no data.").into_owned())
            } else {
                Ok(ExtractedTable {
                    rows,
                    merges: Vec::new(),
                    col_twips: Vec::new(),
                    row_twips: Vec::new(),
                    cell_text_twips: Vec::new(),
                    cell_alignments: Vec::new(),
                    cell_rotations_rad: Vec::new(),
                })
            }
        }
        _ => Err(
            crate::t!("This OLE object does not contain a supported spreadsheet or table.")
                .into_owned(),
        ),
    }
}

/// Extract tabular rows from an embedded OLE file (Excel workbook, ODS,
/// Word DOCX table, or CSV/TSV/TXT).
pub(crate) fn extract_ole_table_rows(
    extracted: &crate::io::ole_embed::ExtractedOleFile,
) -> Result<Vec<Vec<String>>, String> {
    extract_ole_table(extracted).map(|table| table.rows)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_spreadsheet_drop_table(
    path: &std::path::Path,
) -> Result<crate::ui::window::import_dialogs::SpreadsheetDropTable, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let extracted = extract_spreadsheet_table(&bytes)?;
    Ok(crate::ui::window::import_dialogs::SpreadsheetDropTable {
        rows: extracted.rows,
        merges: extracted.merges,
    })
}

#[cfg(not(target_arch = "wasm32"))]
impl OpenCADStudio {
    pub(in crate::app) fn offer_spreadsheet_drop(&mut self, path: std::path::PathBuf) -> Task<Message> {
        let tab = &self.tabs[self.active_tab];
        self.dialogs
            .import_dialogs
            .spreadsheet_drop_queue
            .push_back(crate::ui::window::import_dialogs::SpreadsheetDropState {
                tab_id: tab.id,
                generation: tab.document_generation,
                path,
            });
        Task::none()
    }

    pub(in crate::app) fn present_next_spreadsheet_drop(&mut self) -> bool {
        use crate::app::ModalKind;
        let queue = &mut self.dialogs.import_dialogs.spreadsheet_drop_queue;
        if queue.is_empty() {
            return false;
        }
        queue.retain(|drop| {
            self.tabs
                .iter()
                .any(|tab| tab.id == drop.tab_id && tab.document_generation == drop.generation)
        });
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return false;
        };
        if tab.active_cmd.is_some()
            || self.active_modal.is_some()
            || self.dialog_open(ModalKind::DocxDrop)
            || self.dialog_open(ModalKind::SpreadsheetDrop)
            || self.dialog_open(ModalKind::PdfImportFile)
            || self.dialog_open(ModalKind::PdfPassword)
            || self.dialogs.import_dialogs.docx_drop_read == Some(self.file_jobs.import_window_read)
            || self.dialogs.import_dialogs.spreadsheet_drop_read
                == Some(self.file_jobs.import_window_read)
        {
            return false;
        }
        let queue = &mut self.dialogs.import_dialogs.spreadsheet_drop_queue;
        let Some(drop) = queue.iter().position(|drop| drop.tab_id == tab.id) else {
            return false;
        };
        self.dialogs.import_dialogs.spreadsheet_drop = queue.remove(drop);
        self.reset_modal_geometry();
        self.active_modal = Some(ModalKind::SpreadsheetDrop);
        true
    }

    pub(in crate::app) fn choose_spreadsheet_drop(&mut self, embed: bool) -> Task<Message> {
        use crate::app::ModalKind;
        if !self.enter_tool(ModalKind::SpreadsheetDrop) {
            return Task::none();
        }
        let pending = self.dialogs.import_dialogs.spreadsheet_drop.take();
        self.close_active_modal();
        let Some(crate::ui::window::import_dialogs::SpreadsheetDropState {
            tab_id: id,
            generation,
            path,
        }) = pending
        else {
            return Task::none();
        };
        if self.import_target(id, generation) != Some(self.active_tab) {
            return Task::none();
        }
        let mut ticket = self.start_window_read(ModalKind::SpreadsheetDrop);
        ticket.from_window = false;
        self.dialogs.import_dialogs.spreadsheet_drop_read = Some(ticket.id);
        if embed {
            crate::app::update::background_task(
                "INSERTOBJ",
                move || crate::io::ole_embed::EmbeddedImage::from_document(&path),
                move |result| {
                    Message::FileImport(FileImportMsg::SpreadsheetEmbedReady(
                        id, generation, ticket, result,
                    ))
                },
            )
        } else {
            crate::app::update::background_task(
                "TABLE",
                move || read_spreadsheet_drop_table(&path),
                move |result| {
                    Message::FileImport(FileImportMsg::SpreadsheetTableReady(
                        id, generation, ticket, result,
                    ))
                },
            )
        }
    }

    pub(in crate::app) fn finish_spreadsheet_table_drop(
        &mut self,
        id: u64,
        generation: u64,
        ticket: crate::ui::window::import_dialogs::ReadTicket,
        result: Result<crate::ui::window::import_dialogs::SpreadsheetDropTable, String>,
    ) -> Task<Message> {
        if self.dialogs.import_dialogs.spreadsheet_drop_read == Some(ticket.id) {
            self.dialogs.import_dialogs.spreadsheet_drop_read = None;
        }
        let Some(i) = self.import_target(id, generation) else {
            return Task::none();
        };
        if i != self.active_tab
            || !self.window_read_current(ticket, crate::app::ModalKind::SpreadsheetDrop)
        {
            return Task::none();
        }
        let data = match result {
            Ok(data) => data,
            Err(error) => {
                self.command_line.push_error(&format!("TABLE: {error}"));
                return Task::none();
            }
        };
        let mut table =
            crate::app::annotation_data::pasted_table(&self.tabs[i].scene.session.document, &data.rows);
        for merge in &data.merges {
            if merge.bottom_row < table.rows.len()
                && merge.right_col < table.columns.len()
                && (merge.bottom_row > merge.top_row || merge.right_col > merge.left_col)
            {
                table.merge_cells(*merge);
            }
        }
        crate::entities::table::settle_table(&mut table, &self.tabs[i].scene.session.document);
        use crate::command::CadCommand as _;
        let command =
            crate::modules::annotate::data_link::DataLinkPlaceCommand::unlinked_table(table);
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.push_ucs_to_cmd(i);
        Task::none()
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &[
        "INSERTOBJ",
        "OLEEXPORT",
        "OLELINKS",
        "OLEOPEN",
        "OLETOTABLE",
        "OLEHIDE",
        "OLEQUALITY",
        "OLESTARTUP",
        "OLEFRAME",
        "MSOLESCALE"
    ]
});

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OLEOPEN", "OLEEXPORT", "OLETOTABLE"],
    |app, cmd, i| app.dispatch_ole(cmd, i)
));

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 260,
    dispatch: |app, cmd, i| app.dispatch_ole(cmd, i),
});

#[cfg(test)]
mod tests {
    use super::*;
    use document::compound_file::{
        BinaryRecord, CompoundEntry, CompoundFile, CompoundStorage, CompoundStream,
        CompoundStreamContent,
    };
    use document::entities::{Ole2Frame, OleObjectType};
    use document::types::Vector3;

    fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write as _;
        let mut cursor = std::io::Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
        cursor.into_inner()
    }

    fn minimal_xlsx_bytes() -> Vec<u8> {
        let content_types = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;
        let root_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;
        let workbook = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="Schedule" sheetId="1" r:id="rId1"/>
  </sheets>
</workbook>"#;
        let workbook_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;
        let sheet1 = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1">
      <c r="A1" t="inlineStr"><is><t>Part</t></is></c>
      <c r="B1" t="inlineStr"><is><t>Qty</t></is></c>
    </row>
    <row r="2">
      <c r="A2" t="inlineStr"><is><t>Beam</t></is></c>
      <c r="B2"><v>12</v></c>
    </row>
    <row r="3">
      <c r="A3" t="inlineStr"><is><t>Column</t></is></c>
      <c r="B3"><v>4.5</v></c>
    </row>
    <row r="4">
      <c r="A4" t="inlineStr"><is><t>Total Summary</t></is></c>
    </row>
  </sheetData>
  <mergeCells count="1">
    <mergeCell ref="A4:B4"/>
  </mergeCells>
</worksheet>"#;
        zip_bytes(&[
            ("[Content_Types].xml", content_types),
            ("_rels/.rels", root_rels),
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", workbook_rels),
            ("xl/worksheets/sheet1.xml", sheet1),
        ])
    }

    fn minimal_docx_with_table_bytes() -> Vec<u8> {
        let styles_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr><w:sz w:val="20"/></w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
</w:styles>"#;
        let doc_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Notes</w:t></w:r></w:p>
    <w:tbl>
      <w:tblGrid>
        <w:gridCol w:w="2000"/>
        <w:gridCol w:w="8000"/>
      </w:tblGrid>
      <w:tr>
        <w:trPr><w:trHeight w:val="600"/></w:trPr>
        <w:tc>
          <w:tcPr><w:gridSpan w:val="2"/><w:vAlign w:val="center"/></w:tcPr>
          <w:p>
            <w:pPr><w:jc w:val="center"/></w:pPr>
            <w:r><w:rPr><w:sz w:val="40"/></w:rPr><w:t>TITLE BLOCK</w:t></w:r>
          </w:p>
        </w:tc>
      </w:tr>
      <w:tr>
        <w:tc>
          <w:tcPr><w:vMerge w:val="restart"/><w:vAlign w:val="center"/><w:textDirection w:val="btLr"/></w:tcPr>
          <w:p><w:r><w:t>SIDE</w:t></w:r></w:p>
        </w:tc>
        <w:tc><w:p><w:r><w:t>Top Right</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc>
          <w:tcPr><w:vMerge/></w:tcPr>
          <w:p/>
        </w:tc>
        <w:tc><w:p><w:r><w:t>Bottom Right</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;
        zip_bytes(&[
            ("word/styles.xml", styles_xml),
            ("word/document.xml", doc_xml),
        ])
    }

    fn ole_package_frame(bytes: &[u8]) -> Ole2Frame {
        let upper_left = Vector3::new(10.0, 25.0, 0.0);
        let lower_right = Vector3::new(30.0, 10.0, 0.0);
        let mut ole = Ole2Frame::new();
        ole.ole_object_type = OleObjectType::Embedded;
        ole.upper_left_corner = upper_left;
        ole.lower_right_corner = lower_right;
        ole.envelope = document::entities::OleFrameEnvelope::Geometry {
            marker: 0x5580,
            upper_right: Vector3::new(lower_right.x, upper_left.y, upper_left.z),
            lower_left: Vector3::new(upper_left.x, lower_right.y, lower_right.z),
            extension_records: BinaryRecord::split(
                &[
                    0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0,
                ],
                4096,
            ),
        };
        ole.storage.compound_file = Some(CompoundFile {
            minor_version: 0x003E,
            major_version: 3,
            transaction_signature: 0,
            root: CompoundStorage {
                name: "Root Entry".to_string(),
                class_id: [0; 16],
                state_bits: 0,
                creation_time: 0,
                modified_time: 0,
                entries: vec![CompoundEntry::Stream(CompoundStream {
                    name: "Package".to_string(),
                    class_id: [0; 16],
                    state_bits: 0,
                    creation_time: 0,
                    modified_time: 0,
                    content: CompoundStreamContent::Binary(BinaryRecord::split(bytes, 4096)),
                })],
            },
        });
        ole
    }

    #[test]
    fn embedded_xlsx_ole_converts_to_table_and_exports_xlsx_and_csv() {
        let xlsx = minimal_xlsx_bytes();
        let dir = tempfile::tempdir().unwrap();
        let dwg_path = dir.path().join("with_excel_ole.dwg");

        let mut source_doc = document::Document::new();
        let ole_handle = source_doc
            .add_entity(EntityType::Ole2Frame(Box::new(ole_package_frame(&xlsx))))
            .unwrap();
        document::DwgWriter::write_to_file(&dwg_path, &source_doc).unwrap();

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let reopened = document::DwgReader::from_file(&dwg_path)
            .unwrap()
            .read()
            .unwrap();
        let i = app.active_tab;
        app.tabs[i].scene.session.document = reopened;
        app.tabs[i].scene.select_entity(ole_handle, true);

        // 1. Embedded Excel can be extracted and prompted for OLEOPEN.
        let extracted = match app.tabs[i].scene.session.document.get_entity(ole_handle) {
            Some(EntityType::Ole2Frame(ole)) => crate::io::ole_embed::extract_ole_file(ole).unwrap(),
            other => panic!("expected Ole2Frame, got {other:?}"),
        };
        assert_eq!(extracted.file.name, "ole_workbook.xlsx");
        assert_eq!(
            extract_ole_table_rows(&extracted).unwrap(),
            vec![
                vec!["Part".to_string(), "Qty".to_string()],
                vec!["Beam".to_string(), "12".to_string()],
                vec!["Column".to_string(), "4.5".to_string()],
                vec!["Total Summary".to_string(), String::new()],
            ]
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            assert!(app.ask_open_ole_package(i, ole_handle).is_some());
            app.tabs[i].active_cmd = None;
        }

        // 2. OLETOTABLE NO creates a CAD Table with merges and preserves the source OLE.
        let _ = app.dispatch_command("OLETOTABLE NO");
        app.finish_all_pending_history();
        assert!(app.tabs[i].scene.session.document.get_entity(ole_handle).is_some());
        let tables: Vec<&document::entities::Table> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                EntityType::Table(t) => Some(t.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(tables.len(), 1);
        let table = tables[0];
        assert_eq!(table.insertion_point, Vector3::new(10.0, 25.0, 0.0));
        let total_w: f64 = table.columns.iter().map(|c| c.width).sum();
        assert!((total_w - 20.0).abs() < 1e-6, "expected width 20, got {total_w}");
        assert_eq!(table.rows.len(), 4);
        assert_eq!(table.columns.len(), 2);
        assert!(table
            .merged_ranges
            .contains(&document::entities::table::CellRange::new(3, 0, 3, 1)));
        assert_eq!(table.cell_text(0, 0), Some("Part"));
        assert_eq!(table.cell_text(1, 0), Some("Beam"));
        assert_eq!(table.cell_text(1, 1), Some("12"));
        assert_eq!(table.cell_text(2, 1), Some("4.5"));
        assert_eq!(table.cell_text(3, 0), Some("Total Summary"));

        // 3. OLEEXPORT writes both original .xlsx bytes and converted .csv rows.
        app.tabs[i].scene.session.selection_set.selected.clear();
        app.tabs[i].scene.select_entity(ole_handle, true);
        let out_xlsx = dir.path().join("exported.xlsx");
        let _ = app.dispatch_command(&format!("OLEEXPORT {}", out_xlsx.display()));
        assert_eq!(std::fs::read(&out_xlsx).unwrap(), xlsx);

        let out_csv = dir.path().join("exported.csv");
        let _ = app.dispatch_command(&format!("OLEEXPORT {}", out_csv.display()));
        assert_eq!(
            std::fs::read_to_string(&out_csv).unwrap(),
            "Part,Qty\nBeam,12\nColumn,4.5\nTotal Summary,\n"
        );

        // 4. Undo removes the created Table cleanly.
        app.undo_active_tab();
        let table_count = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, EntityType::Table(_)))
            .count();
        assert_eq!(table_count, 0);
    }

    #[test]
    fn embedded_docx_table_converts_to_cad_table() {
        let docx = minimal_docx_with_table_bytes();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut ole = ole_package_frame(&docx);
        // Simulate inverted Y corners as seen in some DWG files.
        ole.upper_left_corner = Vector3::new(10.0, 10.0, 0.0);
        ole.lower_right_corner = Vector3::new(110.0, 50.0, 0.0);
        let ole_handle = app.tabs[i]
            .scene
            .add_entity(EntityType::Ole2Frame(Box::new(ole)));
        app.tabs[i].scene.select_entity(ole_handle, true);

        // Interactive OLETOTABLE prompts to erase source OLE with default Yes; pressing Enter confirms.
        let _ = app.dispatch_command("OLETOTABLE");
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
            Some("OLETOTABLE")
        );
        let _ = app.update(Message::CommandLine(
            crate::ui::command_line::CommandLineMsg::Submit,
        ));
        app.finish_all_pending_history();

        assert!(
            app.tabs[i].scene.session.document.get_entity(ole_handle).is_none(),
            "default Yes should erase the source OLE object"
        );
        let table = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                EntityType::Table(t) => Some(t.as_ref()),
                _ => None,
            })
            .expect("expected a Table created from DOCX");
        assert_eq!(table.insertion_point, Vector3::new(10.0, 50.0, 0.0));
        let total_w: f64 = table.columns.iter().map(|c| c.width).sum();
        assert!((total_w - 100.0).abs() < 1e-6, "expected width 100, got {total_w}");
        assert!(
            (table.columns[1].width / table.columns[0].width - 4.0).abs() < 1e-6,
            "expected 1:4 column ratio from tblGrid"
        );
        assert_eq!(table.rows.len(), 3);
        assert_eq!(table.columns.len(), 2);
        assert!(table
            .merged_ranges
            .contains(&document::entities::table::CellRange::new(0, 0, 0, 1)));
        assert!(table
            .merged_ranges
            .contains(&document::entities::table::CellRange::new(1, 0, 2, 0)));
        assert_eq!(table.cell_text(0, 0), Some("TITLE BLOCK"));
        assert_eq!(table.cell_text(1, 0), Some("SIDE"));
        assert_eq!(table.cell_text(1, 1), Some("Top Right"));
        assert_eq!(table.cell_text(2, 1), Some("Bottom Right"));

        // Verify per-cell text height scaling (units_per_twip = 100 / 10000 = 0.01), alignment, and vertical text direction.
        let title_h = table.rows[0].cells[0]
            .style
            .as_ref()
            .expect("title style")
            .text_height;
        let body_h = table.rows[1].cells[1]
            .style
            .as_ref()
            .expect("body style")
            .text_height;
        assert!(
            (title_h - 2.88).abs() < 1e-6,
            "expected title height 2.88 (20pt * 0.72 * 0.01), got {title_h}"
        );
        assert!(
            (body_h - 1.44).abs() < 1e-6,
            "expected body height 1.44 (10pt * 0.72 * 0.01), got {body_h}"
        );
        assert_eq!(table.rows[0].cells[0].contents[0].alignment, 5);
        assert!(
            (table.rows[1].cells[0].contents[0].rotation - std::f64::consts::FRAC_PI_2).abs()
                < 1e-6,
            "expected btLr rotation FRAC_PI_2, got {}",
            table.rows[1].cells[0].contents[0].rotation
        );

        // Undo removes the converted Table and restores the erased source OLE object.
        app.undo_active_tab();
        assert!(app.tabs[i].scene.session.document.get_entity(ole_handle).is_some());
        assert!(app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .all(|e| !matches!(e, EntityType::Table(_))));
    }

    #[test]
    fn empty_selection_ole_commands_prompt_and_cancel_cleanly() {
        for cmd in ["OLETOTABLE", "OLEEXPORT", "OLEOPEN"] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            let _ = app.dispatch_command(cmd);
            let active = app.tabs[i].active_cmd.as_ref().expect(cmd);
            assert_eq!(active.name(), cmd);
            assert!(
                active
                    .selection_gathering()
                    .is_some_and(|g| g.is_selection_gathering()),
                "{cmd} should prompt for object selection"
            );
            let _ = app.update(Message::CommandLine(
                crate::ui::command_line::CommandLineMsg::Escape,
            ));
            assert!(app.tabs[i].active_cmd.is_none());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn spreadsheet_drop_queues_during_command_and_escape_skips_one() {
        use crate::ui::command_line::CommandLineMsg;
        use crate::ui::messages::DocumentFileMsg;
        use std::path::PathBuf;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update_root(Message::Command("LINE".into()));
        assert!(app.tabs[app.active_tab].active_cmd.is_some());

        let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FileDropped(
            "first.xlsx".into(),
        )));
        let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FileDropped(
            "second.ods".into(),
        )));
        assert!(!app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));

        let escape = Message::CommandLine(CommandLineMsg::Escape);
        let _ = app.update_root(escape.clone());
        assert!(app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));
        assert_eq!(
            app.dialogs
                .import_dialogs
                .spreadsheet_drop
                .as_ref()
                .unwrap()
                .path,
            PathBuf::from("first.xlsx")
        );

        let _ = app.update_root(escape.clone());
        assert!(app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));
        assert_eq!(
            app.dialogs
                .import_dialogs
                .spreadsheet_drop
                .as_ref()
                .unwrap()
                .path,
            PathBuf::from("second.ods")
        );

        let _ = app.update_root(escape);
        assert!(!app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn spreadsheet_drop_inserts_editable_cad_table_with_merges() {
        use crate::command::StepInput;
        use crate::ui::command_line::CommandLineMsg;
        use crate::ui::messages::DocumentFileMsg;
        use glam::DVec3;

        let dir = tempfile::tempdir().unwrap();
        let xlsx = dir.path().join("schedule.xlsx");
        std::fs::write(&xlsx, minimal_xlsx_bytes()).unwrap();

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FileDropped(xlsx)));
        assert!(app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));

        let task = app.update_root(Message::CommandLine(CommandLineMsg::Finalize));
        assert!(!app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));
        app.drive_headless_task(task)
            .expect("parse dropped spreadsheet off UI thread");

        let active = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("table placement command should be active");
        assert_eq!(active.name(), "TABLE");

        let _ = app.feed_command(StepInput::Point(DVec3::new(10.0, 20.0, 0.0)));
        assert!(app.tabs[i].active_cmd.is_none());

        let table = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find_map(|entity| match entity {
                EntityType::Table(table) => Some(table),
                _ => None,
            })
            .expect("placed CAD table");
        assert_eq!(table.insertion_point, Vector3::new(10.0, 20.0, 0.0));
        assert_eq!(table.rows.len(), 4);
        assert_eq!(table.columns.len(), 2);
        assert_eq!(table.cell_text(0, 0), Some("Part"));
        assert_eq!(table.cell_text(0, 1), Some("Qty"));
        assert_eq!(table.cell_text(1, 0), Some("Beam"));
        assert_eq!(table.cell_text(1, 1), Some("12"));
        assert_eq!(table.cell_text(2, 0), Some("Column"));
        assert_eq!(table.cell_text(2, 1), Some("4.5"));
        assert_eq!(table.cell_text(3, 0), Some("Total Summary"));
        assert!(table
            .merged_ranges
            .contains(&document::entities::table::CellRange::new(3, 0, 3, 1)));

        app.undo_active_tab();
        assert!(app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .all(|e| !matches!(e, EntityType::Table(_))));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn spreadsheet_drop_embeds_original_bytes_as_ole_and_context_menu_sees_it() {
        use crate::command::StepInput;
        use crate::ui::messages::DocumentFileMsg;
        use glam::DVec3;

        let dir = tempfile::tempdir().unwrap();
        let xlsx = dir.path().join("schedule.xlsx");
        let expected_bytes = minimal_xlsx_bytes();
        std::fs::write(&xlsx, &expected_bytes).unwrap();

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FileDropped(xlsx)));
        assert!(app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));

        let task = app.update_root(Message::FileImport(FileImportMsg::SpreadsheetDropEmbed));
        app.drive_headless_task(task)
            .expect("embed dropped spreadsheet with preview or file card");

        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 0.0, 0.0)));

        let (ole_handle, ole) = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find_map(|entity| match entity {
                EntityType::Ole2Frame(ole) => Some((ole.common.handle, ole)),
                _ => None,
            })
            .expect("embedded OLE object");
        assert!(crate::io::ole_embed::has_extractable_ole_file(ole));
        assert_eq!(
            crate::io::ole_embed::packaged_file(ole).unwrap().bytes,
            expected_bytes
        );

        app.tabs[i].scene.session.selection_set.selected.clear();
        app.tabs[i]
            .scene
            .session
            .selection_set
            .selected
            .insert(ole_handle);
        app.note_object_menus();
        let menu = app.current_context_menu();
        let commands: Vec<&str> = menu
            .rows
            .iter()
            .filter_map(|row| match row {
                crate::ui::popup::context_menu::MenuRow::Item(item) => match &item.action {
                    crate::ui::popup::context_menu::MenuAction::Command(cmd) => Some(cmd.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert!(commands.contains(&"OLEOPEN"), "got {commands:?}");
        assert!(commands.contains(&"OLEEXPORT"), "got {commands:?}");
        assert!(commands.contains(&"OLETOTABLE"), "got {commands:?}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn spreadsheet_and_docx_drops_do_not_overlap() {
        use crate::ui::command_line::CommandLineMsg;
        use crate::ui::messages::DocumentFileMsg;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FileDropped(
            "notes.docx".into(),
        )));
        let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FileDropped(
            "schedule.xlsx".into(),
        )));
        assert!(app.dialog_open(crate::app::ModalKind::DocxDrop));
        assert!(!app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));

        let _ = app.update_root(Message::CommandLine(CommandLineMsg::Escape));
        assert!(!app.dialog_open(crate::app::ModalKind::DocxDrop));
        assert!(app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));

        let _ = app.update_root(Message::CommandLine(CommandLineMsg::Escape));
        assert!(!app.dialog_open(crate::app::ModalKind::SpreadsheetDrop));
    }
}

/// A program, script or shortcut that the operating system runs, not opens:
/// an embedded package of one of these types is never started from a
/// drawing (#4851). Only the last extension counts, so `report.pdf.exe` is
/// a program.
#[cfg(not(target_arch = "wasm32"))]
fn is_runnable_file(name: &str) -> bool {
    const RUNNABLE: &[&str] = &[
        "app", "appimage", "application", "bat", "cmd", "com", "command", "cpl", "dll",
        "exe", "gadget", "hta", "inf", "jar", "js", "jse", "lnk", "msc", "msi", "msp",
        "pif", "ps1", "psm1", "reg", "run", "scf", "scr", "sh", "url", "vb", "vbe", "vbs",
        "ws", "wsc", "wsf", "wsh",
    ];
    let name = name.trim_end_matches(['.', ' ']);
    std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RUNNABLE.contains(&e.to_ascii_lowercase().as_str()))
}

/// Tags an unpacked OLE file as coming from elsewhere, so the operating
/// system and the opening program apply their own checks (Windows
/// Mark-of-the-Web, macOS quarantine). Best effort: a file system without
/// streams or attributes keeps the file untagged.
#[cfg(not(target_arch = "wasm32"))]
fn mark_downloaded(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(target_os = "macos")]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = std::process::Command::new("xattr")
            .args(["-w", "com.apple.quarantine"])
            .arg(format!("0081;{secs:x};OpenCADStudio;"))
            .arg(path)
            .status();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod runnable_tests {
    #[test]
    fn programs_and_scripts_are_runnable_documents_are_not() {
        for name in ["setup.exe", "report.pdf.exe", "RUN.BAT", "a.ps1", "doc.lnk", "x.vbs.", "y.cmd "] {
            assert!(super::is_runnable_file(name), "{name}");
        }
        for name in ["report.pdf", "sheet.xlsx", "book.xlsm", "notes", "exe"] {
            assert!(!super::is_runnable_file(name), "{name}");
        }
    }
}
