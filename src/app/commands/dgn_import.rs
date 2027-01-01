//! IMPORT (the Import File window, or a file name on the command line,
//! routed by format) and DGNIMPORT / -DGNIMPORT (the DGN Import window or
//! the command line), and the import itself: a DGN model's layers, text
//! styles, cells and objects added as one undo step, into a new drawing
//! unless the window chose the current one.

use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::io::model_import::{ModelFormat, UpAxis};
use crate::modules::insert::dgn_import::{self, DgnImportCommand, DgnImportRequest, ReferenceMode};
use crate::ui::window::import_dialogs::{
    unsupported_reason, DgnImportState, DgnReadFrom, DgnWindowRead, ImportDialogMsg,
    ImportFileState, Support, TdsImportState, TdsMaterialState, FORMATS,
};
use crate::ui::messages::TabMsg;

/// How many files the Import File window offers as recent.
const RECENT: usize = 5;

/// Picks a file and registers its bytes (the web build reads them only
/// here); `None` when the picker is cancelled.
pub(super) async fn pick(title: String, filters: Vec<(String, Vec<String>)>) -> Option<String> {
    let mut dialog = crate::sys::file_dialog().set_title(title.as_str());
    for (name, extensions) in &filters {
        let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter(name.as_str(), &extensions);
    }
    pick_from(dialog).await
}

pub(super) async fn pick_from(dialog: crate::sys::FileDialog) -> Option<String> {
    let handle = dialog.pick_file().await?;
    let path = crate::sys::handle_path(&handle)
        .to_string_lossy()
        .into_owned();
    let bytes = handle.read().await;
    crate::scene::model::pdf_raster::register_source(&path, Arc::new(bytes));
    Some(path)
}

fn dgn_filters() -> Vec<(String, Vec<String>)> {
    vec![
        (
            "MicroStation DGN (*.dgn)".to_string(),
            vec!["dgn".to_string()],
        ),
        ("All DGN Files (*.*)".to_string(), vec!["*".to_string()]),
    ]
}

fn extension(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Whether a file that the user names for an import can be read.
fn exists(path: &str) -> bool {
    crate::servers::allow_chosen(std::path::Path::new(path));
    crate::scene::model::pdf_raster::source_bytes(path).is_some()
}

/// Whether the file is a DGN model DGNIMPORT reads.
fn is_dgn(path: &str) -> bool {
    crate::scene::model::underlay_vector::dgn_import_models(path)
        .and_then(|models| models.into_iter().next())
        .is_some_and(|model| {
            crate::scene::model::underlay_vector::dgn_import(path, &model, None).is_some()
        })
}

/// What the DGN Import window shows of a file: its design models, the first
/// model read with `code_page`, and a thumbnail of each model (sheet models
/// are not imported). None when it is no DGN model. It reads the file, so
/// it runs on a worker.
fn read_dgn_window(path: &str, code_page: Option<u16>) -> Option<DgnWindowRead> {
    use crate::scene::model::underlay_vector::{dgn_import, dgn_import_models};
    let models = dgn_import_models(path).unwrap_or_default();
    let import = dgn_import(path, models.first()?, code_page)?;
    let thumbs =
        crate::ui::window::pdf_dialogs::item_thumbs(document::entities::UnderlayType::Dgn, path)
            .into_iter()
            .filter(|m| models.contains(&m.label))
            .collect();
    Some(DgnWindowRead {
        models,
        import,
        thumbs,
    })
}

/// The importer a file goes to.
enum Route {
    IfcPlan,
    Pdf,
    /// A DGN model if the read on a worker finds one; else the error.
    Dgn(String),
    Model(ModelFormat),
    Wmf,
    Svg,
    Tds,
    Obj,
}

/// The importer for `path` chosen as `format` (an index of [`FORMATS`]; `None`
/// follows the extension), or why there is none.
fn route(path: &str, format: Option<usize>) -> Result<Route, String> {
    let f = format.map(|k| &FORMATS[k]);
    if let Some(f) = f {
        if let Some(reason) = unsupported_reason(f.support) {
            return Err(format!("{}: {reason}", f.name));
        }
    }
    let ext = extension(path);
    let by_extension = f.is_none_or(|f| f.support == Support::ByExtension);
    // Wavefront OBJ and glTF are not among the listed types; All Files
    // still reads them.
    if by_extension && matches!(ext.as_str(), "obj" | "gltf" | "glb") {
        return Ok(Route::Obj);
    }
    // The chosen format, or the one whose patterns name the extension.
    let named = if by_extension {
        FORMATS
            .iter()
            .find(|f| f.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)))
    } else {
        f
    };
    match named.map(|f| f.name) {
        Some("ACIS") => return Ok(Route::Model(ModelFormat::Sat)),
        Some("STEP") => return Ok(Route::Model(ModelFormat::Step)),
        Some("IGES") => return Ok(Route::Model(ModelFormat::Iges)),
        Some("Metafile") => return Ok(Route::Wmf),
        Some("SVG") => return Ok(Route::Svg),
        Some("3D Studio") => return Ok(Route::Tds),
        Some("IFC (*.ifc)") => return Ok(Route::IfcPlan),
        _ => {}
    }
    let pdf = if by_extension {
        ext == "pdf"
    } else {
        f.is_some_and(|f| f.name == "PDF Files")
    };
    if pdf {
        return Ok(Route::Pdf);
    }
    let dgn_format = f.is_some_and(|f| f.name.contains("DGN"));
    let not_dgn = if dgn_format || ext == "dgn" {
        crate::t!("Invalid or unsupported DGN file.").into_owned()
    } else {
        // Any other extension: the format whose patterns name it.
        let named = FORMATS
            .iter()
            .find(|f| f.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)));
        match named.and_then(|f| unsupported_reason(f.support).map(|r| (f, r))) {
            Some((f, reason)) => format!("{}: {reason}", f.name),
            None => crate::t!("OpenCAD Studio has no importer for this format.").into_owned(),
        }
    };
    // Whether the file is a DGN model is found by a read on a worker.
    if dgn_format || by_extension {
        return Ok(Route::Dgn(not_dgn));
    }
    Err(not_dgn)
}

/// The up axis typed before a file name after IMPORT (`/YUP` or `/ZUP`), and
/// the file name.
fn split_up_axis(rest: &str) -> (Option<UpAxis>, &str) {
    let Some((first, path)) = rest.split_once(char::is_whitespace) else {
        return (None, rest);
    };
    let up = match first.to_ascii_uppercase().as_str() {
        "/YUP" => UpAxis::Y,
        "/ZUP" => UpAxis::Z,
        _ => return (None, rest),
    };
    (Some(up), path.trim().trim_matches('"'))
}

/// What the `which` import window does, for its Help button.
fn import_help(which: &str) -> std::borrow::Cow<'static, str> {
    match which {
        "dgn" => crate::t!(
            "Imports a DGN model as drawing objects: levels as layers, cells as blocks."
        ),
        "3ds" => std::borrow::Cow::Owned(crate::tr!("import-3ds", "help")),
        "3ds-material" => {
            std::borrow::Cow::Owned(crate::tr!("import-3ds-alert", "help"))
        }
        _ => {
            crate::t!("Imports a file of the chosen format with the format's importer.")
        }
    }
}

/// An edit in the 3D Studio Import window.
fn edit_tds_window(s: &mut TdsImportState, message: ImportDialogMsg) {
    match message {
        ImportDialogMsg::TdsCheck(k, on) => {
            if let Some(c) = s.checked.get_mut(k) {
                *c = on;
            }
        }
        ImportDialogMsg::TdsAll => s.checked.iter_mut().for_each(|c| *c = true),
        ImportDialogMsg::TdsClear => s.checked.iter_mut().for_each(|c| *c = false),
        ImportDialogMsg::TdsFilter(k) => s.filter = k.min(4),
        ImportDialogMsg::TdsSearch(text) => s.search = text,
        ImportDialogMsg::TdsLayers(k) => s.layers = k.min(3),
        ImportDialogMsg::TdsMulti(k) => s.multi = k.min(3),
        _ => {}
    }
}

/// An edit in the window that asks for the material of a mesh with several.
fn edit_tds_material_window(s: &mut TdsMaterialState, message: ImportDialogMsg) {
    match message {
        ImportDialogMsg::TdsMatChoice(k) => {
            s.choice = k.min(2);
            s.list_open = false;
        }
        ImportDialogMsg::TdsMatList(open) => s.list_open = open && s.choice == 2,
        ImportDialogMsg::TdsMatPick(k) => {
            let count = s.queue.first().map_or(0, |(_, m)| m.len());
            s.choice = 2;
            s.material = k.min(count);
            s.list_open = false;
        }
        ImportDialogMsg::TdsMatRemember(on) => s.remember = on,
        _ => {}
    }
}

/// An edit in the DGN Import window that leaves its model as read.
fn edit_dgn_window(s: &mut DgnImportState, message: ImportDialogMsg) {
    match message {
        ImportDialogMsg::DgnCurrent(on) => s.current_drawing = on,
        ImportDialogMsg::DgnPrefix(on) => s.prefix_duplicates = on,
        ImportDialogMsg::DgnSub(on) => s.sub_units = on,
        ImportDialogMsg::DgnExplode(on) => s.explode_text_nodes = on,
        ImportDialogMsg::DgnReferences(mode) => s.references = mode,
        ImportDialogMsg::DgnExisting(choice) => s.existing_reference = choice,
        ImportDialogMsg::DgnMappingTab(tab) => s.mapping_tab = tab.min(3),
        _ => {}
    }
}

/// An edit in the Import File window.
fn edit_import_file_window(s: &mut ImportFileState, message: ImportDialogMsg) {
    match message {
        ImportDialogMsg::Path(path) | ImportDialogMsg::Picked(Some(path)) => {
            s.path = path;
            s.error = None;
        }
        ImportDialogMsg::Format(k) => {
            s.format = k.min(FORMATS.len() - 1);
            s.error = None;
        }
        ImportDialogMsg::Search(text) => s.search = text,
        ImportDialogMsg::YUp(on) => s.y_up = on,
        ImportDialogMsg::OnlySupported(on) => s.only_supported = on,
        _ => {}
    }
}

impl OpenCADStudio {
    /// IMPORT, DGNIMPORT and -DGNIMPORT; `None` defers to the other
    /// families.
    pub(super) fn dispatch_import(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = match cmd.trim().split_once(char::is_whitespace) {
            Some((verb, rest)) => (verb.to_ascii_uppercase(), rest.trim().trim_matches('"')),
            None => (cmd.trim().to_ascii_uppercase(), ""),
        };
        let dialog = crate::sys::file_dia();
        match (verb.as_str(), rest.is_empty()) {
            ("IMPORT", true) if dialog => {
                self.open_import_file_dialog();
                Some(Task::none())
            }
            ("IMPORT", true) => {
                use crate::command::{CadCommand, FreeTextValuePromptCommand};
                let command =
                    FreeTextValuePromptCommand::new("_IMPORTFILE", "Enter import file name:");
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                Some(Task::none())
            }
            // A file named after IMPORT (or typed at its prompt).
            ("IMPORT" | "_IMPORTFILE", false) => {
                let (up, path) = split_up_axis(rest);
                Some(self.import_routed(path, None, up))
            }
            ("_IMPORTFILE", true) => Some(Task::none()),
            ("IFC2PLAN", true) => Some(self.begin_ifc_plan()),
            ("IFC2PLAN", false) => Some(self.read_ifc_plan(rest)),
            ("DGNIMPORT", true) if dialog => Some(self.pick_dgn_file()),
            ("DGNIMPORT" | "-DGNIMPORT", _) => {
                use crate::command::CadCommand;
                let command = DgnImportCommand::new();
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                if !rest.is_empty() {
                    return Some(
                        self.feed_command(crate::command::StepInput::Text(rest.to_string())),
                    );
                }
                Some(Task::none())
            }
            _ => None,
        }
    }

    fn pick_dgn_file(&mut self) -> Task<Message> {
        let title = crate::t!("Import DGN File").into_owned();
        Task::perform(pick(title, dgn_filters()), |path| {
            Message::ImportDialog(ImportDialogMsg::DgnPicked(path))
        })
    }

    pub(in crate::app) fn open_import_file_dialog(&mut self) {
        let path = self
            .dialogs.import_dialogs
            .recent
            .first()
            .cloned()
            .unwrap_or_default();
        self.dialogs.import_dialogs.file = Some(ImportFileState {
            path,
            format: 0,
            search: String::new(),
            only_supported: false,
            y_up: false,
            error: None,
        });
        self.active_modal = Some(crate::app::ModalKind::ImportFile);
    }

    /// Reads a file off the UI thread for the DGN Import window, which
    /// opens when the read ends ([`Self::open_dgn_import_dialog`]). `from`
    /// says where an error goes when the file is no DGN model. A panic in
    /// the reader becomes an error on the command line.
    pub(in crate::app) fn read_dgn_for_dialog(
        &mut self,
        path: &str,
        from: DgnReadFrom,
    ) -> Task<Message> {
        self.read_dgn_for_dialog_with(path, from, read_dgn_window)
    }

    /// [`Self::read_dgn_for_dialog`] with the reader given, so a test can
    /// give one that panics.
    fn read_dgn_for_dialog_with(
        &mut self,
        path: &str,
        from: DgnReadFrom,
        reader: fn(&str, Option<u16>) -> Option<DgnWindowRead>,
    ) -> Task<Message> {
        self.command_line.push_info(&format!("Reading {path}…"));
        let code_page = dgn_import::settings().code_page;
        let context = if from == DgnReadFrom::DgnImport {
            "DGNIMPORT"
        } else {
            "IMPORT"
        };
        let ticket = self.start_window_read(crate::app::ModalKind::DgnImport);
        let path = path.to_string();
        let worker_path = path.clone();
        crate::app::update::background_task(
            context,
            move || reader(&worker_path, code_page).map(Arc::new),
            move |read| Message::ImportDialog(ImportDialogMsg::DgnRead(ticket, path, read, from)),
        )
    }

    /// The -DGNIMPORT file name prompt: the file is read off the UI thread,
    /// and the command waits for the read
    /// ([`Self::finish_dgn_import_prompt_read`]). A panic in the reader is
    /// the read's error (`DGNIMPORT failed: <message>`), so the command
    /// goes back to the file name prompt and does not wait for ever.
    pub(in crate::app) fn read_dgn_for_import_prompt(
        &mut self,
        i: usize,
        path: String,
    ) -> Task<Message> {
        self.read_dgn_for_import_prompt_with(
            i,
            path,
            crate::modules::insert::dgn_import::read_models_for_prompt,
        )
    }

    /// [`Self::read_dgn_for_import_prompt`] with the reader given, so a test
    /// can give one that panics.
    pub(in crate::app) fn read_dgn_for_import_prompt_with(
        &mut self,
        i: usize,
        path: String,
        reader: fn(&str) -> Result<Vec<String>, String>,
    ) -> Task<Message> {
        self.command_line.push_info(&format!("Reading {path}…"));
        let tab_id = self.tabs[i].id;
        let worker_path = path.clone();
        crate::app::update::background_task(
            "DGNIMPORT",
            move || {
                // The web build runs the read in place, without unwinding.
                #[cfg(target_arch = "wasm32")]
                {
                    reader(&worker_path)
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader(&worker_path)))
                        .unwrap_or_else(|payload| {
                            Err(format!(
                                "DGNIMPORT failed: {}",
                                crate::app::update::panic_detail(payload)
                            ))
                        })
                }
            },
            move |read| Message::ImportDialog(ImportDialogMsg::DgnPromptRead(tab_id, path, read)),
        )
    }

    /// The end of the prompt's read: the command of that drawing takes it,
    /// if it still waits for that file. In the current drawing the command
    /// goes on (the model prompt or the error); in another drawing it only
    /// takes the models, or goes back to the file name prompt, and its
    /// messages are not shown.
    fn finish_dgn_import_prompt_read(
        &mut self,
        tab_id: u64,
        path: &str,
        read: Result<Vec<String>, String>,
    ) -> Task<Message> {
        let Some(j) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            return Task::none();
        };
        let Some(result) = self.tabs[j]
            .active_cmd
            .as_mut()
            .and_then(|command| command.import_read_mut().and_then(|c| c.on_dgn_import_read(path, read)))
        else {
            return Task::none();
        };
        if j != self.active_tab {
            return Task::none();
        }
        // The rest of a script line goes on after the read.
        let applied = self.apply_cmd_result(result);
        let rest = self.drain_pending_pause_tokens(j);
        Task::batch([applied, rest])
    }

    /// IMPORT with FILEDIA off: finds off the UI thread if the file is a
    /// DGN model; if so, -DGNIMPORT continues with it, else the command
    /// line shows `not_dgn`.
    fn check_dgn_for_import(&mut self, path: &str, not_dgn: String) -> Task<Message> {
        self.check_dgn_for_import_with(path, not_dgn, is_dgn)
    }

    /// [`Self::check_dgn_for_import`] with the check given, so a test can
    /// give one that panics.
    fn check_dgn_for_import_with(
        &mut self,
        path: &str,
        not_dgn: String,
        check: fn(&str) -> bool,
    ) -> Task<Message> {
        self.command_line.push_info(&format!("Reading {path}…"));
        let path = path.to_string();
        let worker_path = path.clone();
        crate::app::update::background_task(
            "IMPORT",
            move || check(&worker_path),
            move |dgn| Message::ImportDialog(ImportDialogMsg::DgnChecked(path, dgn, not_dgn)),
        )
    }

    /// The DGN Import window for a file read off the UI thread; an error
    /// when it is no DGN model, where `from` says. It takes the place of the
    /// Import File window and of its own older copy (Change…). If a
    /// different window opened during the read, the DGN Import window does
    /// not open.
    pub(in crate::app) fn open_dgn_import_dialog(
        &mut self,
        ticket: crate::ui::window::import_dialogs::ReadTicket,
        path: &str,
        read: Option<Arc<DgnWindowRead>>,
        from: DgnReadFrom,
    ) {
        if !self.window_read_current(ticket, crate::app::ModalKind::DgnImport) {
            return;
        }
        let import_file_open = self.active_modal == Some(crate::app::ModalKind::ImportFile);
        let Some(read) = read else {
            match from {
                DgnReadFrom::ImportFileWindow(error) if import_file_open => {
                    if let Some(s) = self.dialogs.import_dialogs.file.as_mut() {
                        s.error = Some(error);
                    }
                }
                DgnReadFrom::ImportFileWindow(error) | DgnReadFrom::Import(error) => {
                    self.command_line.push_error(&error)
                }
                DgnReadFrom::DgnImport => self
                    .command_line
                    .push_error(crate::t!("Invalid or unsupported DGN file.").as_ref()),
            }
            return;
        };
        if self.active_modal.is_some_and(|modal| {
            !matches!(
                modal,
                crate::app::ModalKind::DgnImport | crate::app::ModalKind::ImportFile
            )
        }) {
            self.command_line.push_error(
                "DGN Import cancelled: a different window opened while the file was read.",
            );
            return;
        }
        if from != DgnReadFrom::DgnImport {
            self.remember_import(path);
        }
        if import_file_open {
            self.close_active_modal();
        }
        let import = &read.import;
        // The options chosen last (DGNIMPORTMODE and the kept import
        // settings when the window opens) stay when the file is changed.
        let previous = self.dialogs.import_dialogs.dgn.take();
        let saved = dgn_import::settings();
        let keep =
            |f: fn(&DgnImportState) -> bool, default: bool| previous.as_ref().map_or(default, f);
        self.dialogs.import_dialogs.dgn = Some(DgnImportState {
            path: path.to_string(),
            version: if import.v7 { "V7" } else { "V8" },
            models: read.thumbs.clone(),
            model: 0,
            current_drawing: keep(|s| s.current_drawing, saved.mode != 0),
            prefix_duplicates: keep(|s| s.prefix_duplicates, saved.mode == 2),
            sub_units: keep(|s| s.sub_units, false),
            explode_text_nodes: keep(|s| s.explode_text_nodes, saved.explode_text_nodes),
            code_page: previous.as_ref().map_or(saved.code_page, |s| s.code_page),
            references: previous.as_ref().map_or(saved.references, |s| s.references),
            existing_reference: previous
                .as_ref()
                .map_or(saved.existing_reference, |s| s.existing_reference),
            units: import.unit_names.clone(),
            mapping_tab: previous.as_ref().map_or(0, |s| s.mapping_tab),
            mapping: [0, 1, 2, 3].map(|tab| dgn_import::mapping_rows(import, tab)),
        });
        self.active_modal = Some(crate::app::ModalKind::DgnImport);
    }

    /// Reads the window's model again off the UI thread with the window's
    /// code page; [`Self::apply_dgn_decode`] shows its mapping rows and
    /// unit names when the read ends.
    fn decode_dgn_model(&mut self) -> Task<Message> {
        self.decode_dgn_model_with(crate::scene::model::underlay_vector::dgn_import)
    }

    /// [`Self::decode_dgn_model`] with the reader given, so a test can give
    /// one that panics.
    fn decode_dgn_model_with(
        &mut self,
        reader: fn(
            &str,
            &str,
            Option<u16>,
        ) -> Option<crate::scene::model::underlay_vector::DgnImport>,
    ) -> Task<Message> {
        let Some(s) = self.dialogs.import_dialogs.dgn.as_ref() else {
            return Task::none();
        };
        let Some(model) = s.models.get(s.model).map(|m| m.label.clone()) else {
            return Task::none();
        };
        let path = s.path.clone();
        let code_page = s.code_page;
        let worker_path = path.clone();
        let worker_model = model.clone();
        crate::app::update::background_task(
            "DGNIMPORT",
            move || reader(&worker_path, &worker_model, code_page).map(Arc::new),
            move |import| {
                Message::ImportDialog(ImportDialogMsg::DgnDecoded(path, model, code_page, import))
            },
        )
    }

    /// The mapping rows and unit names of a model read again. A read for a
    /// file, model or code page that the window no longer shows is dropped.
    fn apply_dgn_decode(
        &mut self,
        path: &str,
        model: &str,
        code_page: Option<u16>,
        import: Option<Arc<crate::scene::model::underlay_vector::DgnImport>>,
    ) {
        let (Some(s), Some(import)) = (self.dialogs.import_dialogs.dgn.as_mut(), import) else {
            return;
        };
        let current = s.path == path
            && s.code_page == code_page
            && s.models.get(s.model).is_some_and(|m| m.label == model);
        if current {
            s.mapping = [0, 1, 2, 3].map(|tab| dgn_import::mapping_rows(&import, tab));
            s.units = import.unit_names.clone();
        }
    }

    fn remember_import(&mut self, path: &str) {
        let recent = &mut self.dialogs.import_dialogs.recent;
        recent.retain(|p| p != path);
        recent.insert(0, path.to_string());
        recent.truncate(RECENT);
    }

    /// IMPORT on the command line: the file to its importer.
    /// `up` is the axis the file has pointing up, where one was given.
    fn import_routed(
        &mut self,
        path: &str,
        format: Option<usize>,
        up: Option<UpAxis>,
    ) -> Task<Message> {
        if !exists(path) {
            self.command_line
                .push_error(&format!("File {path} does not exist."));
            return Task::none();
        }
        let routed = route(path, format);
        if up.is_some()
            && !matches!(routed, Ok(Route::Model(ModelFormat::Step | ModelFormat::Iges)) | Err(_))
        {
            self.command_line
                .push_info("The up axis applies to STEP and IGES files only; it is not used here.");
        }
        match routed {
            Ok(Route::IfcPlan) => self.read_ifc_plan(path),
            Ok(Route::Pdf) => {
                self.remember_import(path);
                self.dispatch_command(&format!("_PDFIMPORTFILE {path}"))
            }
            Ok(Route::Dgn(not_dgn)) => {
                if crate::sys::file_dia() {
                    return self.read_dgn_for_dialog(path, DgnReadFrom::Import(not_dgn));
                }
                self.check_dgn_for_import(path, not_dgn)
            }
            Ok(Route::Model(format)) => {
                self.remember_import(path);
                let i = self.active_tab;
                let up = match format {
                    ModelFormat::Step | ModelFormat::Iges => up.unwrap_or_default(),
                    ModelFormat::Sat => UpAxis::Z,
                };
                self.import_model_up(i, path, format, up)
            }
            Ok(Route::Wmf) => {
                self.remember_import(path);
                let i = self.active_tab;
                self.import_wmf(i, path, false)
            }
            Ok(Route::Svg) => {
                self.remember_import(path);
                let i = self.active_tab;
                self.import_svg(i, path, false)
            }
            // The options window opens whatever FILEDIA is.
            Ok(Route::Tds) => {
                self.remember_import(path);
                self.read_tds_for_dialog(path)
            }
            Ok(Route::Obj) => {
                self.remember_import(path);
                self.on_obj_import_path_some(path.into())
            }
            Err(error) => {
                self.command_line.push_error(&error);
                Task::none()
            }
        }
    }

    pub(in crate::app) fn update_import_dialog(
        &mut self,
        message: ImportDialogMsg,
    ) -> Task<Message> {
        let i = self.active_tab;
        match message {
            ImportDialogMsg::Help(which) => {
                self.command_line.push_info(import_help(which).as_ref());
            }
            // ── Import File ──────────────────────────────────────────────
            ImportDialogMsg::Path(_)
            | ImportDialogMsg::Picked(Some(_))
            | ImportDialogMsg::Format(_)
            | ImportDialogMsg::Search(_)
            | ImportDialogMsg::YUp(_)
            | ImportDialogMsg::OnlySupported(_) => {
                if let Some(state) = self.dialogs.import_dialogs.file.as_mut() {
                    edit_import_file_window(state, message);
                }
            }
            ImportDialogMsg::Recent(n) => {
                let path = self.dialogs.import_dialogs.recent.get(n).cloned();
                if let (Some(s), Some(path)) = (self.dialogs.import_dialogs.file.as_mut(), path) {
                    s.path = path;
                    s.error = None;
                }
            }
            ImportDialogMsg::Browse => return self.browse_import_file(),
            ImportDialogMsg::Picked(None) => {}
            ImportDialogMsg::IfcPlan(event) => return self.update_ifc_plan(event),
            ImportDialogMsg::ImportOk => return self.import_chosen_file(i),
            // ── 3D Studio Import ─────────────────────────────────────────
            ImportDialogMsg::TdsChange => {
                let title = crate::t!("Import File").into_owned();
                let filters = vec![("3D Studio (*.3ds)".to_string(), vec!["3ds".to_string()])];
                return Task::perform(pick(title, filters), |path| {
                    Message::ImportDialog(ImportDialogMsg::TdsPicked(path))
                });
            }
            ImportDialogMsg::TdsPicked(Some(path)) => return self.read_tds_for_dialog(&path),
            ImportDialogMsg::TdsRead(ticket, path, scene) => {
                self.open_tds_import_dialog(ticket, &path, scene)
            }
            ImportDialogMsg::TdsConverted(tab_id, generation, request, scene, import) => {
                self.finish_tds_import(tab_id, generation, *request, scene, *import)
            }
            ImportDialogMsg::TdsPicked(None) => {}
            ImportDialogMsg::TdsCheck(..)
            | ImportDialogMsg::TdsAll
            | ImportDialogMsg::TdsClear
            | ImportDialogMsg::TdsFilter(_)
            | ImportDialogMsg::TdsSearch(_)
            | ImportDialogMsg::TdsLayers(_)
            | ImportDialogMsg::TdsMulti(_) => {
                if let Some(state) = self.dialogs.import_dialogs.tds.as_mut() {
                    edit_tds_window(state, message);
                }
            }
            ImportDialogMsg::TdsOk => return self.import_chosen_tds_objects(i),
            // ── Multiple-material mesh ──────────────────────────────────
            ImportDialogMsg::TdsMatChoice(_)
            | ImportDialogMsg::TdsMatList(_)
            | ImportDialogMsg::TdsMatPick(_)
            | ImportDialogMsg::TdsMatRemember(_) => {
                if let Some(state) = self.dialogs.import_dialogs.tds_material.as_mut() {
                    edit_tds_material_window(state, message);
                }
            }
            ImportDialogMsg::TdsMatApply => return self.answer_tds_material(),
            // ── DGN Import ───────────────────────────────────────────────
            ImportDialogMsg::DgnChange => return self.pick_dgn_file(),
            ImportDialogMsg::DgnPicked(Some(path)) => {
                return self.read_dgn_for_dialog(&path, DgnReadFrom::DgnImport)
            }
            ImportDialogMsg::DgnRead(ticket, path, read, from) => {
                self.open_dgn_import_dialog(ticket, &path, read, from)
            }
            ImportDialogMsg::DgnPromptRead(tab_id, path, read) => {
                return self.finish_dgn_import_prompt_read(tab_id, &path, read);
            }
            ImportDialogMsg::DgnChecked(path, dgn, not_dgn) => {
                if !dgn {
                    self.command_line.push_error(&not_dgn);
                    return Task::none();
                }
                self.remember_import(&path);
                return self.dispatch_command(&format!("-DGNIMPORT {path}"));
            }
            ImportDialogMsg::DgnDecoded(path, model, code_page, import) => {
                self.apply_dgn_decode(&path, &model, code_page, import)
            }
            ImportDialogMsg::DgnOpPrepared(tab_id, generation, read) => {
                return self.finish_control_dgn_import(tab_id, generation, *read);
            }
            ImportDialogMsg::DgnPrepared(tab_id, generation, request, prepared) => {
                return self.finish_dgn_import(tab_id, generation, *request, *prepared);
            }
            ImportDialogMsg::DgnBuilt(tab_id, generation, undo_steps, request, built, control) => {
                if control {
                    return self.finish_control_dgn_build(
                        tab_id, generation, undo_steps, *request, *built,
                    );
                }
                return self
                    .finish_dgn_import_build(tab_id, generation, undo_steps, &request, *built)
                    .0;
            }
            ImportDialogMsg::DgnPicked(None) => {}
            ImportDialogMsg::DgnModel(k) => {
                if let Some(s) = self.dialogs.import_dialogs.dgn.as_mut() {
                    if k < s.models.len() {
                        s.model = k;
                        // Re-decode the mapping rows for the page the window
                        // chose, so the layer names match what the import uses.
                        return self.decode_dgn_model();
                    }
                }
            }
            ImportDialogMsg::DgnCurrent(_)
            | ImportDialogMsg::DgnPrefix(_)
            | ImportDialogMsg::DgnSub(_)
            | ImportDialogMsg::DgnExplode(_)
            | ImportDialogMsg::DgnReferences(_)
            | ImportDialogMsg::DgnExisting(_)
            | ImportDialogMsg::DgnMappingTab(_) => {
                if let Some(state) = self.dialogs.import_dialogs.dgn.as_mut() {
                    edit_dgn_window(state, message);
                }
            }
            ImportDialogMsg::DgnCodePage(label) => return self.choose_dgn_code_page(&label),
            ImportDialogMsg::DgnOk => return self.import_chosen_dgn_model(i),
        }
        Task::none()
    }

    /// Browse in the Import File window: the files of the chosen format.
    fn browse_import_file(&self) -> Task<Message> {
        let Some(s) = self.dialogs.import_dialogs.file.as_ref() else {
            return Task::none();
        };
        let f = &FORMATS[s.format];
        let filters = vec![(
            format!("{} ({})", f.name, f.patterns),
            f.extensions.iter().map(|e| e.to_string()).collect(),
        )];
        let title = crate::t!("Import File").into_owned();
        Task::perform(pick(title, filters), |path| {
            Message::ImportDialog(ImportDialogMsg::Picked(path))
        })
    }

    /// OK in the 3D Studio Import window; it stays open while nothing is
    /// ticked.
    fn import_chosen_tds_objects(&mut self, i: usize) -> Task<Message> {
        let Some(state) = self.dialogs.import_dialogs.tds.take() else {
            return Task::none();
        };
        if !state.checked.iter().any(|c| *c) {
            self.dialogs.import_dialogs.tds = Some(state);
            return Task::none();
        }
        self.close_active_modal();
        self.start_tds_import(i, state)
    }

    /// The text code page chosen in the DGN Import window.
    fn choose_dgn_code_page(&mut self, label: &str) -> Task<Message> {
        if let Some(s) = self.dialogs.import_dialogs.dgn.as_mut() {
            // The picker labels map to the page the parser takes; an
            // unknown label keeps the dialog as it was.
            let Some(code_page) =
                crate::modules::insert::dgn_import::code_page_from_label(label)
            else {
                return Task::none();
            };
            s.code_page = code_page;
            // Re-decode the mapping rows and unit names with the new
            // page, the way switching models does, so the preview
            // layer names match the level names the import will use.
            return self.decode_dgn_model();
        }
        Task::none()
    }

    /// OK in the Import File window: imports the file with the importer of
    /// the chosen format, or shows in the window why it cannot.
    fn import_chosen_file(&mut self, i: usize) -> Task<Message> {
        let Some(s) = self.dialogs.import_dialogs.file.as_ref() else {
            return Task::none();
        };
        let path = s.path.trim().trim_matches('"').to_string();
        let format = s.format;
        let error = if path.is_empty() {
            Some(crate::t!("Filename cannot be blank").into_owned())
        } else if !exists(&path) {
            Some(format!("File {path} does not exist."))
        } else {
            None
        };
        let routed = match error {
            Some(error) => Err(error),
            None => route(&path, Some(format)),
        };
        match routed {
            Ok(Route::IfcPlan) => return self.read_ifc_plan(&path),
            Err(error) => {
                if let Some(s) = self.dialogs.import_dialogs.file.as_mut() {
                    s.error = Some(error);
                }
            }
            Ok(Route::Pdf) => {
                self.remember_import(&path);
                self.close_active_modal();
                return self.dispatch_command(&format!("_PDFIMPORTFILE {path}"));
            }
            // The Import File window stays open during the read: the
            // DGN Import window takes its place, or it shows the
            // error.
            Ok(Route::Dgn(not_dgn)) => {
                return self
                    .read_dgn_for_dialog(&path, DgnReadFrom::ImportFileWindow(not_dgn));
            }
            Ok(Route::Model(kind)) => {
                // Asked in the window for these two formats only.
                let up = match kind {
                    ModelFormat::Step | ModelFormat::Iges if s.y_up => UpAxis::Y,
                    _ => UpAxis::Z,
                };
                self.remember_import(&path);
                self.close_active_modal();
                return self.import_model_up(i, &path, kind, up);
            }
            Ok(Route::Wmf) => {
                self.remember_import(&path);
                self.close_active_modal();
                return self.import_wmf(i, &path, false);
            }
            Ok(Route::Svg) => {
                self.remember_import(&path);
                self.close_active_modal();
                return self.import_svg(i, &path, false);
            }
            Ok(Route::Tds) => {
                self.remember_import(&path);
                self.close_active_modal();
                return self.read_tds_for_dialog(&path);
            }
            Ok(Route::Obj) => {
                self.remember_import(&path);
                self.close_active_modal();
                return self.on_obj_import_path_some(path.into());
            }
        }
        Task::none()
    }

    /// OK in the DGN Import window: its choices are kept as the settings of
    /// the next import, and the chosen model is imported.
    fn import_chosen_dgn_model(&mut self, i: usize) -> Task<Message> {
        let Some(s) = self.dialogs.import_dialogs.dgn.as_ref() else {
            return Task::none();
        };
        let request = DgnImportRequest {
            path: s.path.clone(),
            model: s
                .models
                .get(s.model)
                .map(|m| m.label.clone())
                .unwrap_or_default(),
            sub_units: s.sub_units,
            explode_text_nodes: s.explode_text_nodes,
            current_drawing: s.current_drawing,
            prefix_duplicates: s.prefix_duplicates,
            references: s.references,
            existing_reference: s.existing_reference,
            // The window's picker chooses the V7 text code page; it
            // overrides the code-page token the command line stored.
            code_page: s.code_page,
        };
        // The window's choices become DGNIMPORTMODE and the kept
        // settings the command line imports with.
        dgn_import::set_settings(dgn_import::DgnImportSettings {
            mode: match (s.current_drawing, s.prefix_duplicates) {
                (false, _) => 0,
                (true, false) => 1,
                (true, true) => 2,
            },
            explode_text_nodes: s.explode_text_nodes,
            references: s.references,
            existing_reference: s.existing_reference,
            code_page: s.code_page,
        });
        self.prefs.dgn_import = dgn_import::settings();
        self.save_config();
        self.close_active_modal();
        self.run_dgn_import(i, request)
    }

    /// The import: the model and its references read and converted off the
    /// UI thread; [`Self::finish_dgn_import`] places the result when it
    /// arrives, into a new drawing (or the current one), one undo step. The
    /// GUI and positional command keep their command-line error reporting;
    /// a panic in the reader becomes an error on the command line.
    pub(in crate::app) fn run_dgn_import(
        &mut self,
        i: usize,
        request: DgnImportRequest,
    ) -> Task<Message> {
        self.run_dgn_import_with(i, request, dgn_import::prepare_import)
    }

    /// [`Self::run_dgn_import`] with the reader given, so a test can give
    /// one that panics.
    fn run_dgn_import_with(
        &mut self,
        i: usize,
        request: DgnImportRequest,
        reader: fn(
            &DgnImportRequest,
        ) -> Result<dgn_import::PreparedImport, dgn_import::DgnImportError>,
    ) -> Task<Message> {
        let tab_id = self.tabs[i].id;
        let generation = self.tabs[i].document_generation;
        self.command_line
            .push_info(&format!("Reading {}…", request.path));
        let worker_request = request.clone();
        crate::app::update::background_task(
            "DGNIMPORT",
            move || {
                reader(&worker_request).map(|mut prepared| {
                    read_reference_drawings(&worker_request, &mut prepared);
                    prepared
                })
            },
            move |prepared| {
                Message::ImportDialog(ImportDialogMsg::DgnPrepared(
                    tab_id,
                    generation,
                    Box::new(request),
                    Box::new(prepared),
                ))
            },
        )
    }

    /// Places a DGN import read off the UI thread, or shows why it failed.
    /// An import into the current drawing is dropped if that drawing was
    /// closed, replaced or cleared during the read.
    pub(in crate::app) fn finish_dgn_import(
        &mut self,
        tab_id: u64,
        generation: u64,
        request: DgnImportRequest,
        prepared: Result<dgn_import::PreparedImport, dgn_import::DgnImportError>,
    ) -> Task<Message> {
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                self.report_dgn_error(error);
                return Task::none();
            }
        };
        if !request.current_drawing {
            return self.build_dgn_import(request, prepared, false);
        }
        match self.import_target(tab_id, generation) {
            Some(i) => self.place_dgn_import(i, &request, prepared).0,
            None => Task::none(),
        }
    }

    fn report_dgn_error(&mut self, error: dgn_import::DgnImportError) {
        match error {
            dgn_import::DgnImportError::InvalidDgn => self
                .command_line
                .push_error(crate::t!("Invalid or unsupported DGN file.").as_ref()),
            dgn_import::DgnImportError::EmptyModel => self
                .command_line
                .push_error(crate::t!("The DGN model has nothing that can be imported.").as_ref()),
            other => {
                let message = other.to_string();
                self.command_line.push_error(&message);
            }
        }
    }

    /// Places a prepared import, one undo step: into a new drawing unless
    /// the request chose drawing `i`; then the model's reference
    /// attachments as the request says. The count is the model's top-level
    /// converted entities, excluding block-definition members and any
    /// reference entities attached afterwards.
    pub(in crate::app) fn place_dgn_import(
        &mut self,
        i: usize,
        request: &DgnImportRequest,
        prepared: dgn_import::PreparedImport,
    ) -> (Task<Message>, usize) {
        if !request.current_drawing {
            let task = self.update(Message::Tab(TabMsg::New));
            let i = self.active_tab;
            let scene = &self.tabs[i].scene;
            let built = build_import_drawing(
                scene.session.document.clone(),
                scene.view_state.bg_color,
                prepared,
            );
            return (task, self.install_import_drawing(i, request, built));
        }
        let dgn_import::PreparedImport {
            import,
            converted,
            references,
        } = prepared;
        let entities = converted.entities.len();
        self.push_undo_snapshot(i, "DGNIMPORT");
        let naming = if request.prefix_duplicates {
            let stem = std::path::Path::new(&request.path.replace('\\', "/"))
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let prefix = format!("{stem} - {}$0$", request.model);
            Naming::Prefix(dgn_import::symbol_name(&prefix))
        } else {
            Naming::Keep
        };
        let layers = place_converted(&mut self.tabs[i].scene, converted, &naming);
        self.attach_dgn_references(i, request, &import, &layers, references);
        self.tabs[i].dirty = true;
        self.command_line.push_output("Regenerating model.");
        self.refresh_layer_panel();
        self.refresh_properties();
        (Task::none(), entities)
    }

    /// An import into a new drawing: a tab opens now, and its drawing is
    /// built off the UI thread from the document that tab starts with
    /// ([`build_import_drawing`]); [`Self::finish_dgn_import_build`]
    /// installs it when it arrives. Placing 180k objects and tessellating
    /// them for the first view held the UI thread for seconds.
    pub(in crate::app) fn build_dgn_import(
        &mut self,
        request: DgnImportRequest,
        prepared: dgn_import::PreparedImport,
        control: bool,
    ) -> Task<Message> {
        let task = self.update(Message::Tab(TabMsg::New));
        let i = self.active_tab;
        let scene = &self.tabs[i].scene;
        let base = scene.session.document.clone();
        let background = scene.view_state.bg_color;
        let (tab_id, generation) = (self.tabs[i].id, self.tabs[i].document_generation);
        let undo_steps = self.tabs[i].history.undo_stack.len();
        let build = crate::app::update::background_task(
            "DGNIMPORT",
            move || build_import_drawing(base, background, prepared),
            move |built| {
                Message::ImportDialog(ImportDialogMsg::DgnBuilt(
                    tab_id,
                    generation,
                    undo_steps,
                    Box::new(request),
                    Box::new(built),
                    control,
                ))
            },
        );
        Task::batch([task, build])
    }

    /// Installs a drawing built by [`Self::build_dgn_import`] into the tab
    /// it was built for, while that tab is still the empty drawing it was
    /// (`undo_steps` is its undo history then). It is passed over when it
    /// was closed, replaced, edited, saved or is in the middle of a command
    /// or block edit: the import then opens in another new drawing, so
    /// nothing in it is overwritten. Returns the tab the import went into
    /// and the model's object count.
    pub(in crate::app) fn finish_dgn_import_build(
        &mut self,
        tab_id: u64,
        generation: u64,
        undo_steps: usize,
        request: &DgnImportRequest,
        built: dgn_import::BuiltImport,
    ) -> (Task<Message>, usize, usize) {
        let target = self.tabs.iter().position(|tab| {
            tab.id == tab_id
                && tab.document_generation == generation
                && !tab.dirty
                && tab.current_path.is_none()
                && tab.history.undo_stack.len() == undo_steps
                && tab.history.pending.is_none()
                && tab.active_cmd.is_none()
                && tab.active_block_edit_session().is_none()
        });
        let (task, i) = match target {
            Some(i) => (Task::none(), i),
            None => {
                let task = self.update(Message::Tab(TabMsg::New));
                (task, self.active_tab)
            }
        };
        let entities = self.install_import_drawing(i, request, built);
        (task, i, entities)
    }

    /// Puts a built import into drawing `i`, one undo step: the document
    /// and its caches as an open installs them, then the reference
    /// attachments, and the view fitted to it. Returns the model's object
    /// count.
    fn install_import_drawing(
        &mut self,
        i: usize,
        request: &DgnImportRequest,
        built: dgn_import::BuiltImport,
    ) -> usize {
        let dgn_import::BuiltImport {
            document,
            caches,
            layers,
            import,
            references,
            entities,
            added,
        } = built;
        self.push_undo_snapshot(i, "DGNIMPORT");
        // The drawing's own objects (a template's) are kept for undo as
        // they are now, whatever the built document holds for them.
        self.tabs[i].scene.session.document.record_all_entities_for_transaction();
        self.tabs[i].scene.session.document = document;
        self.note_entities_added(i, added);
        // A new drawing opens on Model: no sheet is prepared to run after.
        let deferred_meshes = self.install_derived_caches(i, caches);
        #[cfg(not(target_arch = "wasm32"))]
        self.start_deferred_meshes(i, &deferred_meshes);
        #[cfg(target_arch = "wasm32")]
        let _ = deferred_meshes;
        self.attach_dgn_references(i, request, &import, &layers, references);
        // Measured from the wires prepared with the drawing, not a new
        // tessellation of the whole model.
        self.tabs[i].scene.fit_all();
        self.tabs[i].dirty = true;
        self.command_line.push_output("Regenerating model.");
        self.refresh_layer_panel();
        self.refresh_properties();
        entities
    }

    /// The model's reference attachments, as the request keeps them, on
    /// the model's default level (`layers` maps the model's layer names to
    /// the names they were placed under).
    fn attach_dgn_references(
        &mut self,
        i: usize,
        request: &DgnImportRequest,
        import: &crate::scene::model::underlay_vector::DgnImport,
        layers: &HashMap<String, String>,
        references: Vec<dgn_import::PreparedReference>,
    ) {
        if request.references == ReferenceMode::Ignore {
            return;
        }
        let k = dgn_import::unit_scale(import, request.sub_units);
        // A reference is placed on the model's default level.
        let layer = import
            .levels
            .get(&64)
            .map(|l| dgn_import::symbol_name(&l.0))
            .unwrap_or_else(|| "0".to_string());
        let layer = layers.get(&layer).cloned().unwrap_or(layer);
        for reference in references {
            self.attach_dgn_reference(i, request, reference, k, &layer);
        }
    }

    /// One reference attachment, read off the UI thread with the import
    /// ([`dgn_import::prepare_import`]): its file translated to
    /// "<file>-<model>.dwg" beside it and attached as the external reference
    /// "<file> - <model>", or the file attached as a DGN underlay, at the
    /// attachment's place.
    fn attach_dgn_reference(
        &mut self,
        i: usize,
        request: &DgnImportRequest,
        prepared: dgn_import::PreparedReference,
        units: f64,
        layer: &str,
    ) {
        let dgn_import::PreparedReference {
            reference,
            file,
            model,
            converted,
            drawing,
        } = prepared;
        let path = file.to_string_lossy().into_owned();
        // Sub units scale the placement and the size alike.
        let origin = glam::DVec3::from_array(reference.origin) * units;
        let scale = reference.scale * units;
        if request.references == ReferenceMode::Underlay {
            let mut placed = crate::modules::insert::pdf_attach::underlays_for_pages(
                document::entities::UnderlayType::Dgn,
                std::slice::from_ref(&model),
                origin,
                scale,
                reference.rotation,
            );
            let scene = &mut self.tabs[i].scene;
            for (page, mut entity) in placed.drain(..) {
                let definition = crate::modules::insert::pdf_attach::ensure_underlay_definition(
                    &mut scene.session.document,
                    document::entities::UnderlayType::Dgn,
                    &path,
                    &page,
                );
                if let document::EntityType::Underlay(underlay) = &mut entity {
                    underlay.definition_handle = definition;
                }
                entity.common_mut().layer = layer.to_string();
                scene.add_entity(entity);
            }
            return;
        }
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let target = dgn_import::reference_drawing(&file, &model);
        let read = match drawing {
            Some(Ok(read)) => Some(read),
            Some(Err(error)) => {
                self.command_line.push_error(&error);
                return;
            }
            // Not written and read on a worker (`read_reference_drawings`):
            // a converted model is written here, and the attach reads it.
            None => {
                if let Some(converted) = converted {
                    if let Err(error) = write_reference_drawing(converted, &target) {
                        self.command_line.push_error(&error);
                        return;
                    }
                }
                None
            }
        };
        let xref = crate::modules::insert::xattach::XrefAttachRequest {
            path: target.to_string_lossy().into_owned(),
            overlay: false,
            path_type: crate::io::xref_model::Pathtype::Relative,
            ignore_units: false,
        };
        let name = dgn_import::symbol_name(&format!("{stem} - {model}"));
        let full = crate::modules::insert::xattach::resolve_xref_store_path(&xref.path, None);
        self.command_line
            .push_output(&format!("Attach Xref \"{name}\": {full}"));
        let host = self.tabs[i].current_path.clone();
        let block = crate::modules::insert::xattach::prepare_named_xref_definition_with(
            &mut self.tabs[i].scene,
            &xref,
            host.as_deref(),
            &name,
            read,
        );
        if host.is_none() {
            self.tabs[i].xref_relative_on_save.insert(block.clone());
        }
        self.command_line
            .push_output(&format!("\"{name}\" loaded: {full}"));
        let mut insert = document::entities::Insert::new(
            block,
            document::types::Vector3::new(origin.x, origin.y, origin.z),
        )
        .with_scale(scale, scale, scale)
        .with_rotation(reference.rotation);
        insert.common.layer = layer.to_string();
        insert.common.linetype = "Continuous".to_string();
        self.tabs[i]
            .scene
            .add_entity(document::EntityType::Insert(Box::new(insert)));
        self.refresh_xref_manager();
    }
}

/// How imported names meet the names a drawing already has: a new drawing
/// numbers a clashing layer "<name>_1" and a clashing block or text style
/// "<name>1" (layer 0 and the Standard style are shared); the current
/// drawing either keeps its own definitions or prefixes every imported name
/// (layers 0 and Defpoints excepted).
enum Naming {
    Number,
    Keep,
    Prefix(String),
}

impl Naming {
    fn name(&self, kind: char, name: &str, taken: &dyn Fn(&str) -> bool) -> String {
        match self {
            Naming::Keep => name.to_string(),
            Naming::Prefix(p) => {
                let shared = kind == 'l' && (name == "0" || name.eq_ignore_ascii_case("Defpoints"));
                if shared {
                    name.to_string()
                } else {
                    format!("{p}{name}")
                }
            }
            Naming::Number => {
                let shared = (kind == 'l' && name == "0")
                    || (kind == 's' && name.eq_ignore_ascii_case("Standard"));
                if shared || !taken(name) {
                    return name.to_string();
                }
                let sep = if kind == 'l' { "_" } else { "" };
                (1..)
                    .map(|n| format!("{name}{sep}{n}"))
                    .find(|n| !taken(n))
                    .unwrap_or_default()
            }
        }
    }
}

/// The reference drawings of a translation, for the import's worker: each
/// converted model is written beside its file as "<file>-<model>.dwg", and
/// each drawing is then read, so the placing of the import on the UI thread
/// writes and reads no file. An underlay reads nothing here.
pub(in crate::app) fn read_reference_drawings(
    request: &DgnImportRequest,
    prepared: &mut dgn_import::PreparedImport,
) {
    if matches!(
        request.references,
        ReferenceMode::Ignore | ReferenceMode::Underlay
    ) {
        return;
    }
    for reference in &mut prepared.references {
        let target = dgn_import::reference_drawing(&reference.file, &reference.model);
        if let Some(converted) = reference.converted.take() {
            if let Err(error) = write_reference_drawing(converted, &target) {
                reference.drawing = Some(Err(error));
                continue;
            }
        }
        let base = target.parent().unwrap_or(std::path::Path::new(""));
        reference.drawing = Some(Ok(crate::io::xref::read_xref_file(
            &target.to_string_lossy(),
            base,
            None,
        )));
    }
}

/// An import into a new drawing, built where the caller runs it (a worker,
/// see [`OpenCADStudio::build_dgn_import`]): the converted objects placed
/// into `base`, the document the new drawing starts with, as they are
/// placed on the UI thread; then the scene caches and the first Model view
/// on `background` prepared as an open prepares them.
pub(in crate::app) fn build_import_drawing(
    base: document::Document,
    background: [f32; 4],
    prepared: dgn_import::PreparedImport,
) -> dgn_import::BuiltImport {
    let dgn_import::PreparedImport {
        import,
        converted,
        references,
    } = prepared;
    let entities = converted.entities.len();
    let existing: std::collections::HashSet<document::Handle> =
        base.entities().map(|entity| entity.common().handle).collect();
    let mut scene = crate::scene::Scene::new();
    scene.session.document = base;
    let layers = place_converted(&mut scene, converted, &Naming::Number);
    let document = std::mem::replace(&mut scene.session.document, document::Document::new());
    drop(scene);
    let added = document
        .entities()
        .map(|entity| entity.common().handle)
        .filter(|handle| !existing.contains(handle))
        .collect();
    #[cfg(not(target_arch = "wasm32"))]
    let mut caches = crate::scene::build_derived_caches_with_progress(&document, &|_| {}, None);
    #[cfg(target_arch = "wasm32")]
    let caches = crate::scene::build_derived_caches(&document);
    #[cfg(not(target_arch = "wasm32"))]
    let document = {
        let (document, geometry) =
            crate::scene::prepare_open_geometry(document, &mut caches, background);
        caches.prepared_geometry = Some(geometry);
        document
    };
    #[cfg(target_arch = "wasm32")]
    let _ = background;
    dgn_import::BuiltImport {
        document,
        caches,
        layers,
        import,
        references,
        entities,
        added,
    }
}

/// Writes a translated reference's model as the drawing `target`.
fn write_reference_drawing(
    converted: dgn_import::Converted,
    target: &std::path::Path,
) -> Result<(), String> {
    let mut scene = crate::scene::Scene::new();
    place_converted(&mut scene, converted, &Naming::Number);
    crate::io::save(&scene.session.document, target)
}

/// Adds converted objects to a drawing under the naming rule; returns the
/// layer names as placed.
fn place_converted(
    scene: &mut crate::scene::Scene,
    converted: dgn_import::Converted,
    naming: &Naming,
) -> HashMap<String, String> {
    let layers = add_layers(scene, &converted, naming);
    let styles = add_text_styles(scene, &converted, naming);
    let dim_styles = add_dimension_styles(scene, &converted, naming, &styles);
    let mut blocks: HashMap<String, String> = HashMap::new();
    // Names the drawing has or this import gave, upper-cased: one lookup
    // each, however many blocks the file brings.
    let mut claimed: std::collections::HashSet<String> = scene
        .session.document
        .block_records
        .iter()
        .map(|b| b.name.to_ascii_uppercase())
        .collect();
    for (name, _) in &converted.blocks {
        let taken = |n: &str| claimed.contains(&n.to_ascii_uppercase());
        let target = naming.name('b', name, &taken);
        claimed.insert(target.to_ascii_uppercase());
        blocks.insert(name.clone(), target);
    }
    let fix = |mut entity: document::EntityType| {
        let common = entity.common_mut();
        if let Some(layer) = layers.get(&common.layer) {
            common.layer = layer.clone();
        }
        match &mut entity {
            document::EntityType::Text(t) => {
                if let Some(s) = styles.get(&t.style) {
                    t.style = s.clone();
                }
            }
            document::EntityType::MText(t) => {
                if let Some(s) = styles.get(&t.style) {
                    t.style = s.clone();
                }
            }
            document::EntityType::Insert(insert) => {
                if let Some(b) = blocks.get(&insert.block_name) {
                    insert.block_name = b.clone();
                }
            }
            document::EntityType::Dimension(d) => {
                if let Some(s) = dim_styles.get(&d.base().style_name) {
                    d.base_mut().style_name = s.clone();
                }
            }
            document::EntityType::Leader(l) => {
                if let Some(s) = dim_styles.get(&l.dimension_style) {
                    l.dimension_style = s.clone();
                }
            }
            _ => {}
        }
        entity
    };
    // The definitions are invalidated together once they are all in: one
    // pass per definition walked the whole drawing each time, which made a
    // file with thousands of cells take minutes (#3596).
    let mut added: Vec<(document::Handle, crate::scene::ChangeKind)> = Vec::new();
    let mut records = Vec::new();
    let mut names = Vec::new();
    for (name, entities) in converted.blocks {
        let target = &blocks[&name];
        if scene.session.document.block_records.get(target).is_some() {
            continue;
        }
        let entities = entities
            .into_iter()
            .map(|e| placed_dimension_text(&scene.session.document, fix(e)))
            .collect();
        if let Ok((record, handles)) =
            scene.define_block_from_owned_entities_unbumped(entities, target, &crate::command::EntityTransform::Translate(glam::DVec3::ZERO))
        {
            scene.bind_outline_hatches(&handles);
            added.extend(handles.into_iter().map(|h| (h, crate::scene::ChangeKind::Added)));
            records.push(record);
            names.push(target.clone());
        }
    }
    if !records.is_empty() {
        scene.bump_entities_restyled_with_block_deps(&added, &records, &names);
    }
    // One batch: adding them one at a time published a geometry change per
    // object, 2 s of a 180k-object import.
    let entities = converted
        .entities
        .into_iter()
        .map(|entity| placed_dimension_text(&scene.session.document, fix(entity)))
        .collect();
    let handles = scene.add_entities(entities);
    scene.bind_outline_hatches(&handles);
    layers
}

/// Adds the converted layers the drawing has not; the names as placed.
fn add_layers(
    scene: &mut crate::scene::Scene,
    converted: &dgn_import::Converted,
    naming: &Naming,
) -> HashMap<String, String> {
    let mut layers: HashMap<String, String> = HashMap::new();
    for (name, color) in &converted.layers {
        let doc = &scene.session.document;
        let taken = |n: &str| doc.layers.iter().any(|l| l.name.eq_ignore_ascii_case(n));
        let target = naming.name('l', name, &taken);
        if !scene
            .session.document
            .layers
            .iter()
            .any(|l| l.name.eq_ignore_ascii_case(&target))
        {
            let mut layer = document::tables::Layer::new(target.as_str());
            layer.handle = scene.session.document.allocate_handle();
            layer.color = *color;
            if converted.layers_off.contains(name) {
                layer.flags.off = true;
            }
            let _ = scene.session.document.layers.add(layer);
        }
        layers.insert(name.clone(), target);
    }
    layers
}

/// Adds the converted text styles the drawing has not; the names as placed.
fn add_text_styles(
    scene: &mut crate::scene::Scene,
    converted: &dgn_import::Converted,
    naming: &Naming,
) -> HashMap<String, String> {
    let mut styles: HashMap<String, String> = HashMap::new();
    for (name, font) in &converted.styles {
        let doc = &scene.session.document;
        let taken = |n: &str| {
            doc.text_styles
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case(n))
        };
        let target = naming.name('s', name, &taken);
        if !scene
            .session.document
            .text_styles
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&target))
        {
            let mut style = document::tables::TextStyle::new(target.as_str());
            style.handle = scene.session.document.allocate_handle();
            style.font_file = font.clone();
            let _ = scene.session.document.text_styles.add(style);
        }
        styles.insert(name.clone(), target);
    }
    styles
}

/// Adds the converted dimension styles the drawing has not; the names as
/// placed. `styles` are the names of the text styles as placed.
fn add_dimension_styles(
    scene: &mut crate::scene::Scene,
    converted: &dgn_import::Converted,
    naming: &Naming,
    styles: &HashMap<String, String>,
) -> HashMap<String, String> {
    // Dimension styles take the values the file gives them, their text in
    // the text style they name and closed arrows (a leader none); without
    // values, the drawing's style of the same name (else the current one).
    let mut dim_styles: HashMap<String, String> = HashMap::new();
    for (name, values) in &converted.dim_styles {
        let doc = &scene.session.document;
        let taken = |n: &str| {
            doc.dim_styles
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case(n))
        };
        let target = naming.name('s', name, &taken);
        if !scene
            .session.document
            .dim_styles
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&target))
        {
            let doc = &scene.session.document;
            let base = values.clone().or_else(|| {
                doc.dim_styles
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(name))
                    .or_else(|| {
                        doc.dim_styles.iter().find(|s| {
                            s.name
                                .eq_ignore_ascii_case(&doc.header.current_dimstyle_name)
                        })
                    })
                    .cloned()
            });
            let mut style =
                base.unwrap_or_else(|| document::tables::DimStyle::new(target.as_str()));
            if values.is_some() {
                let text = styles
                    .get(&style.dimtxsty)
                    .cloned()
                    .unwrap_or_else(|| style.dimtxsty.clone());
                if let Some(t) = scene
                    .session.document
                    .text_styles
                    .iter()
                    .find(|t| t.name.eq_ignore_ascii_case(&text))
                {
                    style.dimtxsty = t.name.clone();
                    style.dimtxsty_handle = t.handle;
                }
                let arrow = crate::entities::arrowheads::resolve(&mut scene.session.document, "_Closed");
                style.dimblk1 = arrow.unwrap_or(document::Handle::NULL);
                style.dimblk2 = style.dimblk1;
                style.dimldrblk =
                    crate::entities::arrowheads::resolve(&mut scene.session.document, "_None")
                        .unwrap_or(document::Handle::NULL);
            }
            style.name = target.clone();
            style.handle = scene.session.document.allocate_handle();
            let _ = scene.session.document.dim_styles.add(style);
        }
        dim_styles.insert(name.clone(), target);
    }
    dim_styles
}

/// A dimension whose text the user has not placed gets the place its style
/// lays the text out at in this drawing.
fn placed_dimension_text(
    document: &document::Document,
    mut entity: document::EntityType,
) -> document::EntityType {
    if let document::EntityType::Dimension(d) = &mut entity {
        if !d.base().text_user_positioned {
            if let Some(p) = crate::entities::dimension::automatic_text_position(document, d) {
                d.base_mut().text_middle_point = p;
            }
        }
    }
    entity
}

#[cfg(test)]
mod dgn_dialog_tests {
    use super::*;
    use crate::ui::window::pdf_dialogs::PageThumb;

    fn stub_dialog() -> DgnImportState {
        DgnImportState {
            path: "/tmp/no-such-ocs-drawing.dgn".into(),
            version: "V7",
            models: vec![PageThumb {
                label: "Default".into(),
                image: None,
            }],
            model: 0,
            current_drawing: false,
            prefix_duplicates: false,
            sub_units: false,
            explode_text_nodes: false,
            code_page: None,
            references: crate::modules::insert::dgn_import::ReferenceMode::Translate,
            existing_reference: crate::modules::insert::dgn_import::ExistingReference::Prompt,
            units: ("m".into(), "mm".into()),
            mapping_tab: 0,
            mapping: Default::default(),
        }
    }

    #[test]
    fn dialog_code_page_choice_stores_the_v7_page() {
        use crate::modules::insert::dgn_import::DgnImportSettings;
        let _own = crate::modules::insert::dgn_import::OwnSettings::take();
        // The checkbox must win over the stored code page for this window
        // even when a command-line import earlier kept 1250.
        dgn_import::set_settings(DgnImportSettings {
            mode: 0,
            explode_text_nodes: false,
            references: crate::modules::insert::dgn_import::ReferenceMode::Translate,
            existing_reference: crate::modules::insert::dgn_import::ExistingReference::Prompt,
            code_page: Some(1250),
        });
        let mut app = OpenCADStudio::new_for_test();
        app.dialogs.import_dialogs.dgn = Some(stub_dialog());

        let _ = app.update_import_dialog(ImportDialogMsg::DgnCodePage(
            crate::modules::insert::dgn_import::code_page_label(None),
        ));
        assert_eq!(
            app.dialogs.import_dialogs.dgn.as_ref().expect("dialog").code_page,
            None
        );

        // Unticking and importing resets the stored page to the default; the
        // stub path only fails the import itself, after the choice is stored.
        let _ = app.update_import_dialog(ImportDialogMsg::DgnOk);
        assert_eq!(dgn_import::settings().code_page, None);

        let mut app = OpenCADStudio::new_for_test();
        app.dialogs.import_dialogs.dgn = Some(stub_dialog());
        let _ = app.update_import_dialog(ImportDialogMsg::DgnCodePage(
            crate::modules::insert::dgn_import::code_page_label(Some(1250)),
        ));
        let _ = app.update_import_dialog(ImportDialogMsg::DgnOk);
        assert_eq!(dgn_import::settings().code_page, Some(1250));
        // Unpicked defaults stay the plain 1252: the label round-trips.
        assert_eq!(
            crate::modules::insert::dgn_import::code_page_label(None),
            "Windows-1252 (Western, default)"
        );
        assert_eq!(
            crate::modules::insert::dgn_import::code_page_from_label(
                &crate::modules::insert::dgn_import::code_page_label(Some(1257))
            ),
            Some(Some(1257))
        );
    }
}

#[cfg(test)]
mod dgn_worker_tests {
    use super::*;
    use crate::modules::insert::dgn_import::{test_files, ExistingReference, PreparedImport};

    fn app_with_new_drawing() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A V7 file with one line, registered under a name of its own.
    fn v7_file(name: &str) -> String {
        let path = format!("memory://dgn-worker-{name}-{}.dgn", std::process::id());
        crate::scene::model::pdf_raster::register_source(
            &path,
            Arc::new(test_files::minimal_v7_line()),
        );
        path
    }

    fn junk_file(name: &str) -> String {
        let path = format!("memory://dgn-worker-{name}-{}.dgn", std::process::id());
        crate::scene::model::pdf_raster::register_source(
            &path,
            Arc::new(b"not a design file".to_vec()),
        );
        path
    }

    fn request(path: &str, current_drawing: bool) -> DgnImportRequest {
        DgnImportRequest {
            path: path.to_string(),
            model: "Default".to_string(),
            sub_units: false,
            explode_text_nodes: false,
            current_drawing,
            prefix_duplicates: false,
            references: ReferenceMode::Ignore,
            existing_reference: ExistingReference::Prompt,
            code_page: None,
        }
    }

    fn last_line(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .last()
            .map(|entry| entry.text.clone())
            .unwrap_or_default()
    }

    fn lines(app: &OpenCADStudio, i: usize) -> usize {
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|e| matches!(e, document::EntityType::Line(_)))
            .count()
    }

    fn panicking_check(_: &str) -> bool {
        panic!("check failed")
    }

    fn panicking_window_reader(_: &str, _: Option<u16>) -> Option<DgnWindowRead> {
        panic!("window reader failed")
    }

    fn panicking_import_reader(
        _: &DgnImportRequest,
    ) -> Result<PreparedImport, dgn_import::DgnImportError> {
        panic!("import reader failed")
    }

    fn panicking_decoder(
        _: &str,
        _: &str,
        _: Option<u16>,
    ) -> Option<crate::scene::model::underlay_vector::DgnImport> {
        panic!("decoder failed")
    }

    /// A decoder whose model has unit names that the test file does not
    /// have, so a test sees whether the window took its result.
    fn feet_decoder(
        _: &str,
        _: &str,
        _: Option<u16>,
    ) -> Option<crate::scene::model::underlay_vector::DgnImport> {
        Some(crate::scene::model::underlay_vector::DgnImport {
            unit_names: ("ft".into(), "in".into()),
            ..Default::default()
        })
    }

    /// The window opens only when the read on the worker ends.
    #[test]
    fn the_window_opens_only_when_its_read_ends() {
        let mut app = app_with_new_drawing();
        let path = v7_file("window");
        let task = app.read_dgn_for_dialog(&path, DgnReadFrom::DgnImport);
        assert!(app.active_modal.is_none(), "no window during the read");
        assert_eq!(last_line(&app), format!("ⓘ Reading {path}…"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::DgnImport));
        let s = app.dialogs.import_dialogs.dgn.as_ref().expect("window state");
        assert_eq!(s.path, path);
        assert_eq!(s.version, "V7");
        assert_eq!(s.units, ("m".to_string(), "mm".to_string()));
    }

    #[test]
    fn a_panic_in_the_window_read_is_an_error() {
        let mut app = app_with_new_drawing();
        let path = v7_file("window-panic");
        let task =
            app.read_dgn_for_dialog_with(&path, DgnReadFrom::DgnImport, panicking_window_reader);
        app.drive_headless_task(task).expect("the read task");
        assert!(app.active_modal.is_none());
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DGNIMPORT failed: window reader failed")
        );
    }

    /// If a different window opened during the read, the DGN Import window
    /// does not take its place.
    #[test]
    fn a_window_opened_during_the_read_stays() {
        let mut app = app_with_new_drawing();
        let path = v7_file("window-other");
        let task = app.read_dgn_for_dialog(&path, DgnReadFrom::DgnImport);
        app.active_modal = Some(crate::app::ModalKind::About);
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::About));
        assert!(app.dialogs.import_dialogs.dgn.is_none());
        assert!(app
            .command_line
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("DGN Import cancelled")));
    }

    /// A window closed while its Change… read runs does not open again
    /// when the read ends.
    #[test]
    fn a_window_closed_during_a_change_read_stays_closed() {
        let mut app = app_with_new_drawing();
        let first = app.read_dgn_for_dialog(&v7_file("closed-first"), DgnReadFrom::DgnImport);
        app.drive_headless_task(first).expect("the first read");
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::DgnImport));
        let task = app.read_dgn_for_dialog(&v7_file("closed-change"), DgnReadFrom::DgnImport);
        let _ = app.update(Message::CloseModal);
        app.drive_headless_task(task).expect("the change read");
        assert_eq!(app.active_modal, None);
    }

    /// When two reads overlap, the window shows the newer file, also when
    /// the older read ends last.
    #[test]
    fn only_the_newest_read_fills_the_window() {
        let mut app = app_with_new_drawing();
        let older_path = v7_file("older");
        let newer_path = v7_file("newer");
        let older = app.read_dgn_for_dialog(&older_path, DgnReadFrom::DgnImport);
        let newer = app.read_dgn_for_dialog(&newer_path, DgnReadFrom::DgnImport);
        app.drive_headless_task(newer).expect("the newer read");
        app.drive_headless_task(older).expect("the older read");
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::DgnImport));
        let s = app.dialogs.import_dialogs.dgn.as_ref().expect("window state");
        assert_eq!(s.path, newer_path);
    }

    /// IMPORT in the Import File window: the window stays open during the
    /// read; a file that is no DGN model shows the error there, a DGN model
    /// opens the DGN Import window in its place.
    #[test]
    fn the_import_file_window_waits_for_the_read() {
        let mut app = app_with_new_drawing();
        for (path, dgn) in [(junk_file("import-junk"), false), (v7_file("import"), true)] {
            app.open_import_file_dialog();
            let s = app.dialogs.import_dialogs.file.as_mut().unwrap();
            s.path = path.clone();
            s.format = 1; // MicroStation DGN
            let task = app.update_import_dialog(ImportDialogMsg::ImportOk);
            assert_eq!(app.active_modal, Some(crate::app::ModalKind::ImportFile));
            app.drive_headless_task(task).expect("the read task");
            if dgn {
                assert_eq!(app.active_modal, Some(crate::app::ModalKind::DgnImport));
                assert_eq!(app.dialogs.import_dialogs.recent.first(), Some(&path));
            } else {
                assert_eq!(app.active_modal, Some(crate::app::ModalKind::ImportFile));
                assert_eq!(
                    app.dialogs.import_dialogs.file.as_ref().unwrap().error.as_deref(),
                    Some("Invalid or unsupported DGN file.")
                );
                assert!(!app.dialogs.import_dialogs.recent.contains(&path));
                app.close_active_modal();
            }
        }
    }

    /// IMPORT on the command line or from a script: the error goes to the
    /// command line, also when the Import File window is open (the
    /// automation `run` operation sends IMPORT and the file name apart, so
    /// that window opens first). After OK in an Import File window that
    /// closed during the read, the error also goes to the command line.
    #[test]
    fn a_command_line_import_shows_the_error_on_the_command_line() {
        let mut app = app_with_new_drawing();
        app.open_import_file_dialog();
        let path = junk_file("command-line-junk");
        let from = DgnReadFrom::Import("not a DGN model".into());
        let task = app.read_dgn_for_dialog(&path, from);
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("not a DGN model")
        );
        assert!(app.dialogs.import_dialogs.file.as_ref().unwrap().error.is_none());

        app.active_modal = None;
        let from = DgnReadFrom::ImportFileWindow("closed window".into());
        let task = app.read_dgn_for_dialog(&path, from);
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("closed window")
        );
        assert!(app.dialogs.import_dialogs.file.as_ref().unwrap().error.is_none());
    }

    /// A model number that the window does not list changes nothing and
    /// reads nothing; a listed one is read again on a worker.
    #[test]
    fn only_a_listed_model_is_read_again() {
        let mut app = app_with_new_drawing();
        let path = v7_file("model-choice");
        window(&mut app, &path);
        assert_eq!(app.dialogs.import_dialogs.dgn.as_ref().unwrap().models.len(), 1);
        let task = app.update_import_dialog(ImportDialogMsg::DgnModel(1));
        assert_eq!(task.units(), 0);
        assert_eq!(app.dialogs.import_dialogs.dgn.as_ref().unwrap().model, 0);
        let task = app.update_import_dialog(ImportDialogMsg::DgnModel(0));
        assert!(task.units() > 0, "the read runs as a task");
        app.drive_headless_task(task).expect("the decode task");
        assert!(app.command_line.last_error.is_none());
    }

    /// IMPORT with FILEDIA off: -DGNIMPORT starts only for a DGN model.
    #[test]
    fn import_without_the_window_checks_the_file_first() {
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let junk = junk_file("check-junk");
        let task = app.check_dgn_for_import(&junk, "not a DGN model".into());
        app.drive_headless_task(task).expect("the check task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("not a DGN model")
        );
        assert!(app.tabs[i].active_cmd.is_none());

        let path = v7_file("check");
        let task = app.check_dgn_for_import(&path, "not a DGN model".into());
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "nothing starts during the read"
        );
        app.drive_headless_task(task).expect("the check task");
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "-DGNIMPORT asks for the model"
        );
        assert_eq!(app.dialogs.import_dialogs.recent.first(), Some(&path));
    }

    #[test]
    fn a_panic_in_the_check_is_an_error() {
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let path = v7_file("check-panic");
        let task = app.check_dgn_for_import_with(&path, "not a DGN model".into(), panicking_check);
        app.drive_headless_task(task).expect("the check task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("IMPORT failed: check failed")
        );
        assert!(app.tabs[i].active_cmd.is_none());
    }

    /// The import places nothing itself: the model is read and converted
    /// on a worker, and only the result places the line, as one undo step.
    #[test]
    fn the_import_is_placed_only_when_its_read_ends() {
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let path = v7_file("import-current");
        app.finish_all_pending_history();
        let undo = app.tabs[i].history.undo_stack.len();
        let task = app.run_dgn_import(i, request(&path, true));
        assert_eq!(lines(&app, i), 0, "nothing is placed during the read");
        assert_eq!(last_line(&app), format!("ⓘ Reading {path}…"));
        app.drive_headless_task(task).expect("the import task");
        assert_eq!(lines(&app, i), 1);
        app.finish_all_pending_history();
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
        assert!(app.tabs[i].dirty);
    }

    #[test]
    fn a_panic_in_the_import_read_is_an_error() {
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let tabs = app.tabs.len();
        let path = v7_file("import-panic");
        let task = app.run_dgn_import_with(i, request(&path, false), panicking_import_reader);
        app.drive_headless_task(task).expect("the import task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DGNIMPORT failed: import reader failed")
        );
        assert_eq!(app.tabs.len(), tabs, "no new drawing");
        assert_eq!(lines(&app, i), 0);
    }

    #[test]
    fn a_file_that_is_no_dgn_model_is_an_error_after_the_read() {
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let path = junk_file("import-junk-run");
        let task = app.run_dgn_import(i, request(&path, true));
        app.drive_headless_task(task).expect("the import task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("Invalid or unsupported DGN file.")
        );
    }

    /// An import into the current drawing is dropped if that drawing was
    /// replaced during the read; an import into a new drawing is not.
    #[test]
    fn only_an_import_into_a_replaced_drawing_is_dropped() {
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let path = v7_file("import-replaced");
        let task = app.run_dgn_import(i, request(&path, true));
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.drive_headless_task(task).expect("the import task");
        assert_eq!(lines(&app, app.active_tab), 0, "dropped");
        assert!(app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.contains("was replaced")));

        let tabs = app.tabs.len();
        let i = app.active_tab;
        let task = app.run_dgn_import(i, request(&path, false));
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.drive_headless_task(task).expect("the import task");
        assert!(app.tabs.len() > tabs, "a new drawing");
        assert_eq!(lines(&app, app.active_tab), 1);
    }

    /// The read of an import into a new drawing, ended: the drawing it goes
    /// into, and the task that builds it.
    fn read_into_a_new_drawing(app: &mut OpenCADStudio, name: &str) -> (usize, Task<Message>) {
        let path = v7_file(name);
        let request = request(&path, false);
        let prepared = dgn_import::prepare_import(&request).expect("read");
        let origin = app.active_tab;
        let (tab_id, generation) = (app.tabs[origin].id, app.tabs[origin].document_generation);
        let task = app.finish_dgn_import(tab_id, generation, request, Ok(prepared));
        (app.active_tab, task)
    }

    /// An import into a new drawing opens the drawing when its read ends,
    /// but places nothing on the UI thread: the drawing is built on a
    /// worker and goes into that tab when it arrives, as one undo step.
    /// Undo takes the imported objects out again, redo puts them back.
    #[test]
    fn a_new_drawing_is_built_off_the_ui_thread() {
        let mut app = app_with_new_drawing();
        let tabs = app.tabs.len();
        let (i, task) = read_into_a_new_drawing(&mut app, "build-new");
        assert_eq!(app.tabs.len(), tabs + 1, "the new drawing opens at once");
        assert_eq!(lines(&app, i), 0, "nothing is placed on the UI thread");
        assert!(task.units() > 0, "the build runs as a task");
        app.finish_all_pending_history();
        let undo = app.tabs[i].history.undo_stack.len();
        let empty: std::collections::HashSet<_> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle)
            .collect();
        app.drive_headless_task(task).expect("the build task");
        let imported: Vec<_> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| !empty.contains(h))
            .collect();
        assert!(!imported.is_empty());
        assert_eq!(app.tabs.len(), tabs + 1, "no other drawing");
        assert_eq!(lines(&app, i), 1);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
        assert!(app.tabs[i].dirty);

        app.undo_active_tab();
        let document = &app.tabs[i].scene.session.document;
        assert_eq!(document.entities().count(), empty.len(), "undo removes the import");
        // A block record keeps listing an undone object (as for any undone
        // add), so redo needs no re-linking; the object itself is gone.
        assert!(
            imported.iter().all(|h| document.get_entity(*h).is_none()),
            "no imported object is left"
        );
        app.redo_active_tab();
        assert_eq!(lines(&app, i), 1, "redo puts it back");
    }

    /// A new drawing saved while its import was built is left alone too.
    #[test]
    fn a_new_drawing_saved_during_the_build_is_left_alone() {
        let mut app = app_with_new_drawing();
        let tabs = app.tabs.len();
        let (i, task) = read_into_a_new_drawing(&mut app, "build-saved");
        // What saving it does: a path, and nothing unsaved.
        app.tabs[i].current_path = Some(std::path::PathBuf::from("/tmp/ocs-dgn-saved.dwg"));
        app.drive_headless_task(task).expect("the build task");
        assert_eq!(lines(&app, i), 0, "the saved drawing is left alone");
        assert_eq!(app.tabs.len(), tabs + 2, "another new drawing");
        assert_eq!(lines(&app, app.active_tab), 1);
    }

    /// A new drawing changed while its import was built keeps the change:
    /// the import opens in another new drawing instead.
    #[test]
    fn a_new_drawing_changed_during_the_build_is_left_alone() {
        let mut app = app_with_new_drawing();
        let tabs = app.tabs.len();
        let (i, task) = read_into_a_new_drawing(&mut app, "build-edited");
        // What an edit in the drawing does to it.
        app.tabs[i].dirty = true;
        app.drive_headless_task(task).expect("the build task");
        assert_eq!(lines(&app, i), 0, "the changed drawing is left alone");
        assert_eq!(app.tabs.len(), tabs + 2, "another new drawing");
        assert_ne!(app.active_tab, i);
        assert_eq!(lines(&app, app.active_tab), 1);
    }

    fn window(app: &mut OpenCADStudio, path: &str) {
        let task = app.read_dgn_for_dialog(path, DgnReadFrom::DgnImport);
        app.drive_headless_task(task).expect("the read task");
        assert!(app.dialogs.import_dialogs.dgn.is_some());
    }

    /// A model read again for the code page the window shows changes the
    /// window when it ends; a read for a code page that the window no
    /// longer shows is dropped.
    #[test]
    fn only_a_current_decode_changes_the_window() {
        let mut app = app_with_new_drawing();
        let path = v7_file("decode");
        window(&mut app, &path);
        let task = app.decode_dgn_model_with(feet_decoder);
        app.dialogs.import_dialogs.dgn.as_mut().unwrap().code_page = Some(1250);
        app.drive_headless_task(task).expect("the decode task");
        let units = &app.dialogs.import_dialogs.dgn.as_ref().unwrap().units;
        assert_eq!(
            units,
            &("m".to_string(), "mm".to_string()),
            "stale: dropped"
        );

        let task = app.decode_dgn_model_with(feet_decoder);
        app.drive_headless_task(task).expect("the decode task");
        let units = &app.dialogs.import_dialogs.dgn.as_ref().unwrap().units;
        assert_eq!(units, &("ft".to_string(), "in".to_string()));
    }

    #[test]
    fn a_code_page_change_reads_the_model_on_a_worker() {
        let mut app = app_with_new_drawing();
        let path = v7_file("decode-page");
        window(&mut app, &path);
        let label = crate::modules::insert::dgn_import::code_page_label(Some(1250));
        let task = app.update_import_dialog(ImportDialogMsg::DgnCodePage(label));
        assert!(task.units() > 0, "the read runs as a task");
        assert_eq!(
            app.dialogs.import_dialogs.dgn.as_ref().unwrap().code_page,
            Some(1250)
        );
        app.drive_headless_task(task).expect("the decode task");
        assert!(app.command_line.last_error.is_none());
    }

    #[test]
    fn a_panic_in_the_decode_is_an_error_and_the_window_stays() {
        let mut app = app_with_new_drawing();
        let path = v7_file("decode-panic");
        window(&mut app, &path);
        let task = app.decode_dgn_model_with(panicking_decoder);
        app.drive_headless_task(task).expect("the decode task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DGNIMPORT failed: decoder failed")
        );
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::DgnImport));
    }

    /// The UI half of a translated reference: the converted model is
    /// written beside its file and attached as an external reference.
    #[test]
    fn a_translated_reference_is_written_and_attached() {
        let folder = std::env::temp_dir().join(format!("ocs-dgn-attach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let host = v7_file("attach-host");
        let prepared = dgn_import::prepare_import(&request(&host, true)).expect("read");
        let reference = dgn_import::PreparedReference {
            reference: Default::default(),
            file: folder.join("site.dgn"),
            model: "Default".to_string(),
            converted: Some(prepared.converted.clone()),
            drawing: None,
        };
        let prepared = PreparedImport {
            references: vec![reference],
            ..prepared
        };
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let mut translate = request(&host, true);
        translate.references = ReferenceMode::Translate;
        let _ = app.place_dgn_import(i, &translate, prepared);
        let written = folder.join("site-Default.dwg").is_file();
        let document = &app.tabs[i].scene.session.document;
        let inserts: Vec<String> = document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Insert(insert) => Some(insert.block_name.clone()),
                _ => None,
            })
            .collect();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(written, "the drawing is written");
        assert_eq!(inserts, ["site - Default"], "the reference is attached");
        assert!(document.block_records.get("site - Default").is_some());
    }

    /// The folder that [`with_a_reference`] puts its reference file in.
    fn reference_folder(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("ocs-dgn-worker-{name}-{}", std::process::id()))
    }

    /// A reader for the worker tests: the request's model, with one
    /// translated reference attachment, "site.dgn" in the folder named by
    /// the request's model file.
    fn with_a_reference(
        request: &DgnImportRequest,
    ) -> Result<PreparedImport, dgn_import::DgnImportError> {
        let prepared = dgn_import::prepare_import(request)?;
        let folder = request.path.rsplit('-').nth(1).unwrap_or_default();
        let reference = dgn_import::PreparedReference {
            reference: Default::default(),
            file: reference_folder(folder).join("site.dgn"),
            model: "Default".to_string(),
            converted: Some(prepared.converted.clone()),
            drawing: None,
        };
        Ok(PreparedImport {
            references: vec![reference],
            ..prepared
        })
    }

    /// The layers that a reference brought into the drawing.
    fn reference_layers(app: &OpenCADStudio, i: usize) -> usize {
        app.tabs[i]
            .scene
            .session.document
            .layers
            .iter()
            .filter(|layer| layer.name.starts_with("site - Default|"))
            .count()
    }

    /// A translated reference is written and read on the import's worker:
    /// the drawing is attached from that read, so the UI thread reads no
    /// file. Here the file is gone before the result reaches it.
    #[test]
    fn a_translated_reference_is_written_and_read_on_the_worker() {
        let folder = reference_folder("written");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let mut translate = request(&v7_file("written"), true);
        translate.references = ReferenceMode::Translate;
        let task = app.run_dgn_import_with(i, translate, with_a_reference);
        let message = OpenCADStudio::first_task_message(task);
        let written = folder.join("site-Default.dwg");
        let on_worker = written.is_file();
        let _ = std::fs::remove_dir_all(&folder);
        let task = app.update(message);
        app.drive_headless_task(task).expect("the import's task");
        assert!(on_worker, "the worker writes the drawing");
        assert!(app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("site - Default")
            .is_some());
        assert!(reference_layers(&app, i) > 0, "the worker's read is merged");
    }

    /// A reference drawing that cannot be written is reported, and is not
    /// attached; the model is still placed.
    #[test]
    fn a_reference_drawing_that_cannot_be_written_is_reported() {
        let folder = reference_folder("unwritable");
        let _ = std::fs::remove_dir_all(&folder);
        let mut app = app_with_new_drawing();
        let i = app.active_tab;
        let errors = app.command_line.error_revision;
        let mut translate = request(&v7_file("unwritable"), true);
        translate.references = ReferenceMode::Translate;
        let task = app.run_dgn_import_with(i, translate, with_a_reference);
        app.drive_headless_task(task).expect("the import's task");
        assert_ne!(
            app.command_line.error_revision, errors,
            "the error is shown"
        );
        assert!(app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("site - Default")
            .is_none());
        assert_eq!(
            app.tabs[i].history.undo_stack.len(),
            1,
            "the model is placed"
        );
    }
}

#[cfg(test)]
mod dgn_prompt_read_tests {
    use super::*;
    use crate::command::StepInput;
    use crate::modules::insert::dgn_import::test_files;

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A file registered under a name of its own: a V7 file with one line,
    /// or bytes that are no design file.
    fn file(name: &str, dgn: bool) -> String {
        let path = format!("memory://dgn-prompt-{name}-{}.dgn", std::process::id());
        let bytes = if dgn {
            test_files::minimal_v7_line()
        } else {
            b"not a design file".to_vec()
        };
        crate::scene::model::pdf_raster::register_source(&path, Arc::new(bytes));
        path
    }

    fn prompt(app: &OpenCADStudio, i: usize) -> String {
        app.tabs[i]
            .active_cmd
            .as_ref()
            .map(|command| command.prompt())
            .unwrap_or_default()
    }

    fn history(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn at_file_name(app: &mut OpenCADStudio) {
        let _ = app.update(Message::Command("-DGNIMPORT".to_string()));
        assert_eq!(
            prompt(app, app.active_tab),
            "Enter filename for DGN import:"
        );
    }

    /// The file name prompt reads the file on a worker: the command waits,
    /// after a `Reading` line, input waits, and the model prompt follows the
    /// read.
    #[test]
    fn the_file_name_prompt_waits_for_the_read() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = file("waits", true);
        at_file_name(&mut app);
        let read = app.feed_command(StepInput::Text(path.clone()));
        assert_eq!(prompt(&app, i), "Reading the file…");
        assert!(
            history(&app).contains(&format!("Reading {path}…")),
            "{}",
            history(&app)
        );
        let _ = app.feed_command(StepInput::Text("other.dgn".to_string()));
        assert_eq!(prompt(&app, i), "Reading the file…");
        app.drive_headless_task(read).expect("the read task");
        assert_eq!(prompt(&app, i), "Enter name of model or [?] <Default>:");
    }

    /// A file that is no DGN model gives the reader's error when the read
    /// ends, and the command asks for the file name again.
    #[test]
    fn a_bad_file_gives_its_error_when_the_read_ends() {
        let mut app = new_app();
        let i = app.active_tab;
        at_file_name(&mut app);
        let read = app.feed_command(StepInput::Text(file("bad", false)));
        app.drive_headless_task(read).expect("the read task");
        assert!(app.command_line.last_error.is_some());
        assert_eq!(prompt(&app, i), "Enter filename for DGN import:");
    }

    /// A reader that panics gives an error, and the command asks for the
    /// file name again; it does not wait for ever.
    #[test]
    fn a_reader_panic_asks_for_the_file_again() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = file("panics", true);
        at_file_name(&mut app);
        let _ = app.feed_command(StepInput::Text(path.clone()));
        let read = app.read_dgn_for_import_prompt_with(i, path, |_| panic!("a reader bug"));
        app.drive_headless_task(read).expect("the read task");
        assert!(
            history(&app).contains("DGNIMPORT failed: a reader bug"),
            "{}",
            history(&app)
        );
        assert_eq!(prompt(&app, i), "Enter filename for DGN import:");
    }

    /// The read of a file named before the command started again changes
    /// nothing; the read of the file named now goes on.
    #[test]
    fn the_read_of_an_older_file_name_changes_nothing() {
        let mut app = new_app();
        let i = app.active_tab;
        at_file_name(&mut app);
        let older = app.feed_command(StepInput::Text(file("older", false)));
        let _ = app.feed_command(StepInput::Escape);
        at_file_name(&mut app);
        let newer = app.feed_command(StepInput::Text(file("newer", true)));
        app.drive_headless_task(older).expect("the older read");
        assert_eq!(prompt(&app, i), "Reading the file…");
        assert!(app.command_line.last_error.is_none());
        app.drive_headless_task(newer).expect("the newer read");
        assert_eq!(prompt(&app, i), "Enter name of model or [?] <Default>:");
    }

    /// A read in a drawing that is not the current one moves that drawing's
    /// command on, and a failed read there shows nothing here.
    #[test]
    fn a_read_in_another_drawing_moves_its_command_on_quietly() {
        for (name, dgn, expected) in [
            (
                "elsewhere-good",
                true,
                "Enter name of model or [?] <Default>:",
            ),
            ("elsewhere-bad", false, "Enter filename for DGN import:"),
        ] {
            let mut app = new_app();
            let i = app.active_tab;
            at_file_name(&mut app);
            let read = app.feed_command(StepInput::Text(file(name, dgn)));
            app.push_test_document();
            app.active_tab = app.tabs.len() - 1;
            app.drive_headless_task(read).expect("the read task");
            assert!(app.command_line.last_error.is_none(), "{name}");
            assert_eq!(prompt(&app, i), expected, "{name}");
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 170,
    dispatch: |app, cmd, i| app.dispatch_import(cmd, i),
});
