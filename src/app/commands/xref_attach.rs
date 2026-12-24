//! Attaching drawing references: ATTACH / XATTACH (file picker, then the
//! Attach External Reference dialog), the -XREF command line, the `?` list,
//! and the commit that creates the definition and its INSERT as one undo step.

use super::*;
use crate::io::xref_model::Pathtype;
use crate::modules::insert::xattach::{IMAGE_EXTENSIONS, POINT_CLOUD_EXTENSIONS};
use crate::modules::insert::xattach::{
    existing_reference, path_to_block_name, stored_path, XAttachCommand, XrefAttachRequest,
    XrefPlacement,
};
use crate::modules::insert::xref_cmd::display_path;
use crate::ui::window::xref_attach::{XrefAttachMsg, XrefAttachState};
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::messages::AttachFileMsg;

/// ATTACH's file types, in the reference order (the picker counts from 1). The
/// type without extensions lists every drawing.
const ATTACH_FILTERS: &[(&str, &[&str])] = &[
    ("All image files", IMAGE_EXTENSIONS),
    ("DWF files (*.dwfx; *.dwf)", &["dwfx", "dwf"]),
    ("MicroStation DGN (*.dgn)", &["dgn"]),
    ("All DGN Files (*.*)", &["*"]),
    ("PDF files (*.pdf)", &["pdf"]),
    ("Point Cloud (*.rcp; *.rcs; *.las)", POINT_CLOUD_EXTENSIONS),
    ("Drawing", &[]),
    ("All files (*.*)", &["*"]),
    ("IFC (*.ifc)", &["ifc"]),
];
const ALL_DGN_FILTER: u32 = 4;

/// What the window's read of a chosen file finds: its thumbnail and units
/// (0 when the file cannot be read).
type AttachFileRead = (Option<iced::widget::image::Handle>, i16);

/// The window's read of a chosen file, on a worker: the thumbnail, and the
/// units of the whole drawing.
#[cfg(not(target_arch = "wasm32"))]
fn read_attach_file(path: &str) -> AttachFileRead {
    let file = std::path::Path::new(path);
    let preview = crate::io::thumbnail::read_handle(file);
    let read = read_reference(
        path,
        file.parent().unwrap_or_else(|| std::path::Path::new(".")),
    );
    let units = read.insertion_units().unwrap_or(0);
    (preview, units)
}

#[cfg(target_arch = "wasm32")]
fn read_attach_file(_path: &str) -> AttachFileRead {
    (None, 0)
}

/// ATTACH's picker result as the messages that carry it on.
fn attach_picked(result: Result<(std::path::PathBuf, u32), String>) -> Message {
    match result {
        Ok((path, filter)) => Message::AttachFile(AttachFileMsg::AttachPicked(path, filter)),
        Err(error) => Message::AttachFile(AttachFileMsg::AttachPickResult(Err(error))),
    }
}

impl OpenCADStudio {
    /// DWFATTACH / DGNATTACH on the command line: with a file, from its
    /// sheet / model prompt; without one, from the path prompt.
    pub(super) fn start_underlay_attach(
        &mut self,
        i: usize,
        kind: document::entities::UnderlayType,
        file: &str,
    ) {
        use crate::command::CadCommand;
        let insunits = self.tabs[i].scene.session.document.header.insertion_units;
        let mut command =
            crate::modules::insert::pdf_attach::PdfAttachCommand::for_kind(kind, insunits);
        if !file.trim().is_empty() {
            if let Some(crate::command::CmdResult::ReportError(message)) =
                command.on_text_input(file)
            {
                self.command_line.push_rejection(&message);
            }
        }
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// Commands owned here; `None` defers to the other families.
    pub(super) fn dispatch_xref_attach(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let upper = cmd.to_ascii_uppercase();
        let (verb, rest) = match cmd.split_once(char::is_whitespace) {
            Some((verb, rest)) => (verb.to_ascii_uppercase(), rest.trim()),
            None => (upper.clone(), ""),
        };
        // FILEDIA 0, or no window, sends the picking commands to their
        // command-line forms.
        let dialog = crate::sys::file_dia() && !self.lifecycle.headless;
        match (verb.as_str(), rest.is_empty()) {
            ("ATTACH", true) if dialog => Some(Task::done(Message::AttachFile(AttachFileMsg::AttachPick))),
            ("ATTACH", true) | ("-ATTACH", _) => {
                use crate::command::CadCommand;
                let command = crate::modules::insert::xref_cmd::AttachCommand::new();
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                if !rest.is_empty() {
                    return Some(
                        self.feed_command(crate::command::StepInput::Text(rest.to_string())),
                    );
                }
                Some(Task::none())
            }
            ("DWFATTACH", true) if dialog => Some(Task::done(Message::AttachFile(AttachFileMsg::UnderlayAttachPick(
                document::entities::UnderlayType::Dwf,
            )))),
            ("DGNATTACH", true) if dialog => Some(Task::done(Message::AttachFile(AttachFileMsg::UnderlayAttachPick(
                document::entities::UnderlayType::Dgn,
            )))),
            // A file after DWFATTACH / DGNATTACH, or the - forms, go on the
            // command line.
            ("DWFATTACH" | "-DWFATTACH", _) => {
                self.start_underlay_attach(i, document::entities::UnderlayType::Dwf, rest);
                Some(Task::none())
            }
            ("DGNATTACH" | "-DGNATTACH", _) => {
                self.start_underlay_attach(i, document::entities::UnderlayType::Dgn, rest);
                Some(Task::none())
            }
            // POINTCLOUDATTACH picks the file; with a file, or as
            // -POINTCLOUDATTACH, it asks on the command line.
            ("POINTCLOUDATTACH", true) if dialog => Some(Task::done(Message::AttachFile(AttachFileMsg::PointCloudAttachPick))),
            ("POINTCLOUDATTACH" | "-POINTCLOUDATTACH", _) => {
                use crate::command::CadCommand;
                let command = crate::modules::insert::pc_attach::PointCloudAttachCommand::new()
                    .with_coordinate_system(self.has_projected_system(i));
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                if !rest.is_empty() {
                    return Some(
                        self.feed_command(crate::command::StepInput::Text(rest.to_string())),
                    );
                }
                Some(Task::none())
            }
            ("XATTACH", true) if dialog => Some(Task::done(Message::AttachFile(AttachFileMsg::XAttachPick))),
            ("XATTACH", true) => {
                let command =
                    crate::modules::insert::xref_cmd::XrefCommand::attach(self.saved_xref_paths(i));
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                Some(Task::none())
            }
            // A file named on the command line skips the picker.
            // Handled at once, so the placement it starts belongs to this
            // command line (automation included).
            ("ATTACH", false) => Some(self.update(Message::AttachFile(AttachFileMsg::AttachPickResult(Ok(
                std::path::PathBuf::from(rest.trim_matches('"')),
            ))))),
            ("XATTACH", false) => {
                let path = rest.trim_matches('"');
                if self.refuse_missing_file(path) {
                    return Some(self.finish_dispatch(cmd));
                }
                let path = std::path::PathBuf::from(path);
                // A point cloud is no drawing: it has a window of its own.
                let extension = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
                if extension.is_some_and(|e| POINT_CLOUD_EXTENSIONS.contains(&e.as_str())) {
                    return Some(self.read_point_cloud_for_attach(path));
                }
                Some(self.open_xref_attach_dialog(path))
            }
            // XREF opens the External References palette; -XREF asks on the
            // command line. Both keep their argument forms for scripts.
            // EXTERNALREFERENCES is a start registration, not part of the
            // blocks family, so it is called directly: routing it through
            // dispatch_blocks fell through to the legacy XREF list.
            ("XREF", true) | ("XREFSHOW", true) => super::blocks::start_externalreferences(self, cmd, i),
            ("-XREF", true) => {
                let command =
                    crate::modules::insert::xref_cmd::XrefCommand::new(self.saved_xref_paths(i));
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                Some(Task::none())
            }
            ("XREFLIST", _) => {
                self.list_xrefs(i, if rest.is_empty() { "*" } else { rest });
                Some(self.finish_dispatch(cmd))
            }
            ("XREFATTACHFILE", false) | ("XREFOVERLAYFILE", false) => {
                let request = XrefAttachRequest {
                    path: rest.trim_matches('"').to_string(),
                    overlay: verb == "XREFOVERLAYFILE",
                    // The reference default (REFPATHTYPE 1): relative once the
                    // drawing is saved, the full path before that.
                    path_type: Pathtype::Relative,
                    ignore_units: false,
                };
                Some(self.start_xref_attach(i, request, XrefPlacement::on_screen(), "-XREF"))
            }
            _ => None,
        }
    }

    /// Says that the file typed after a command is not there. Asking for it
    /// also permits a server the user named.
    pub(in crate::app) fn refuse_missing_file(&mut self, path: &str) -> bool {
        crate::servers::allow_chosen(std::path::Path::new(path));
        let there = crate::scene::model::pdf_raster::registered_source_bytes(path).is_some()
            || std::path::Path::new(path).is_file();
        if !there {
            self.command_line.push_error(&format!(
                "{} not found.",
                crate::entities::underlay::display_path(path)
            ));
        }
        !there
    }

    /// Saved paths by reference name, for -XREF.
    fn saved_xref_paths(&self, i: usize) -> Vec<(String, String)> {
        self.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .filter(|br| br.flags.is_xref || br.flags.is_xref_overlay)
            .map(|br| (br.name.clone(), br.xref_path.clone()))
            .collect()
    }

    /// `-XREF ?` — the reference table as the reference application prints it,
    /// with the live status column (Loaded / Unloaded / Not found / …) the
    /// palette shows.
    fn list_xrefs(&mut self, i: usize, pattern: &str) {
        let entries = self.refresh_xref_report(i);
        let rows: Vec<(String, String, String, String)> = entries
            .iter()
            .filter(|e| e.parent_key.is_none() && e.kind == crate::io::xref_model::RefKind::DwgXref)
            .filter(|e| pattern == "*" || crate::io::xref_model::wildcard_match(&e.name, pattern))
            .map(|e| {
                let kind = match e.ref_type {
                    crate::io::xref_model::RefType::Overlay => "Overlay",
                    crate::io::xref_model::RefType::Attach => "Attach",
                };
                (
                    e.name.clone(),
                    kind.to_string(),
                    crate::ui::window::xref_manager::status_text(e.status).into_owned(),
                    display_path(&e.saved_path),
                )
            })
            .collect();
        let out = &mut self.command_line;
        out.push_output("");
        out.push_output(&format!(
            "{:<34}{:<13}{:<12}{}",
            "Xref name", "Xref Type", "Status", "Path"
        ));
        out.push_output(&format!(
            "{:<34}{:<13}{:<12}{}",
            "----------------------", "---------", "--------", "----------"
        ));
        out.push_output("");
        for (name, kind, status, path) in &rows {
            out.push_output(&format!(
                "{:<34}{:<13}{:<12}{}",
                format!("\"{name}\""),
                kind,
                status,
                path
            ));
        }
        out.push_output("");
        out.push_output(&format!("Total Xref(s): {}", rows.len()));
    }

    /// Checks the file, reports it the way the reference does, then asks
    /// for whatever is left on-screen (or commits straight away).
    pub(in crate::app) fn start_xref_attach(
        &mut self,
        i: usize,
        request: XrefAttachRequest,
        placement: XrefPlacement,
        label: &'static str,
    ) -> Task<Message> {
        if crate::io::xref::ifc_slice::is_ifc(std::path::Path::new(&request.path)) {
            return self.read_ifc_slice(std::path::Path::new(&request.path));
        }
        self.start_xref_attach_with(i, request, placement, label, read_preview)
    }

    /// [`Self::start_xref_attach`] with the ghost's reader given, so a test
    /// can give one that panics.
    pub(in crate::app) fn start_xref_attach_with(
        &mut self,
        i: usize,
        request: XrefAttachRequest,
        placement: XrefPlacement,
        label: &'static str,
        reader: PreviewReader,
    ) -> Task<Message> {
        let name = path_to_block_name(&request.path);
        let full = crate::modules::insert::xattach::resolve_xref_store_path(&request.path, None);
        crate::servers::allow_chosen(std::path::Path::new(&full));
        let host = self.tabs[i].current_path.clone();
        if let Some(host) = host.as_deref() {
            if crate::modules::insert::xattach::is_self_attach(host, &full, host.parent()) {
                self.command_line.push_rejection(
                    "Error: Possible circular reference to current drawing. *Invalid*",
                );
                return Task::none();
            }
        }
        let existing = existing_reference(&self.tabs[i].scene, &name);
        if let Some(existing) = existing.as_ref() {
            self.command_line
                .push_output(&format!("Xref \"{}\" has already been defined.", existing));
            self.command_line.push_output("Using existing definition.");
            crate::modules::insert::xattach::load_empty_reference(
                &mut self.tabs[i].scene,
                existing,
                host.as_deref(),
            );
        } else {
            let verb = if request.overlay {
                format!("Overlay Xref \"{}\": {}", name, display_path(&full))
            } else {
                format!("Attach Xref \"{}\": {}", name, display_path(&full))
            };
            self.command_line.push_output(&verb);
            if !std::path::Path::new(&full).is_file() {
                let file = std::path::Path::new(&full.replace('\\', "/"))
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or(full.clone());
                self.command_line
                    .push_output(&format!("\"{}\" cannot be found.", file));
                self.command_line.push_rejection("*Invalid*");
                return Task::none();
            }
            self.command_line
                .push_output(&format!("\"{}\" loaded.", name));
        }
        let command = XAttachCommand::new(request.clone(), placement, label);
        if let Some(entity) = command.immediate() {
            return self.commit_xref_attach(i, request, entity);
        }
        // A reference already in the drawing gives its ghost at once; a
        // file's ghost is read off the UI thread and comes when the read
        // ends ([`Self::finish_xref_preview`]).
        let (command, task) = match existing.as_deref() {
            Some(name) => {
                let scene = &self.tabs[i].scene;
                let units = scene
                    .session.document
                    .block_records
                    .get(name)
                    .map(|br| br.units)
                    .unwrap_or(0);
                let wires = scene.block_preview_wires(name);
                (
                    command.with_preview(
                        wires,
                        if request.ignore_units { 1.0 } else { self.xref_unit(i, units) },
                    ),
                    Task::none(),
                )
            }
            None => (command, self.read_xref_preview_with(i, full, reader)),
        };
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        task
    }

    /// Drawing units per reference unit, for a reference in `units`.
    fn xref_unit(&self, i: usize, units: i16) -> f64 {
        let host_units = self.tabs[i].scene.session.document.header.insertion_units;
        crate::app::properties::insert_unit_scale(host_units, units).unwrap_or(1.0)
    }

    /// Reads the placement ghost of the file at `path` off the UI thread.
    fn read_xref_preview_with(
        &mut self,
        i: usize,
        path: String,
        reader: PreviewReader,
    ) -> Task<Message> {
        let tab_id = self.tabs[i].id;
        let generation = self.tabs[i].document_generation;
        let worker_path = path.clone();
        crate::app::update::background_task(
            "XATTACH",
            move || reader(&worker_path),
            move |read| {
                Message::Xref(XrefMsg::Attach(XrefAttachMsg::PreviewRead(
                    tab_id,
                    generation,
                    Box::new((path, read)),
                )))
            },
        )
    }

    /// The end of the ghost's read: the attach that asked for it gets its
    /// ghost, if it still waits in that drawing for the same file. A result
    /// for a drawing that was closed, replaced or cleared is dropped.
    fn finish_xref_preview(
        &mut self,
        tab_id: u64,
        generation: u64,
        path: String,
        read: crate::ui::window::xref_attach::XrefPreviewRead,
    ) -> Task<Message> {
        let Some((entities, units)) = read else {
            return Task::none();
        };
        let Some(i) = self.import_target(tab_id, generation) else {
            return Task::none();
        };
        let waits = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.xref_attach().and_then(|c| c.xattach_request()))
            .is_some_and(|request| {
                crate::modules::insert::xattach::resolve_xref_store_path(&request.path, None)
                    == path
            });
        if !waits {
            return Task::none();
        }
        let wires = self.tabs[i].scene.wires_for_entities(&entities);
        let ignore_units = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.xref_attach().and_then(|c| c.xattach_request()))
            .is_some_and(|request| request.ignore_units);
        let unit = if ignore_units { 1.0 } else { self.xref_unit(i, units) };
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = command.xref_attach_mut() { c.on_xref_preview(wires, unit) }
        }
        Task::none()
    }

    /// The reference's attach: a reference already in the drawing is used at
    /// once; else its file is read off the UI thread, and the definition and
    /// its INSERT are committed when the read ends
    /// ([`Self::finish_xref_attach`]). The command ends now.
    pub(in crate::app) fn commit_xref_attach(
        &mut self,
        i: usize,
        request: XrefAttachRequest,
        entity: document::EntityType,
    ) -> Task<Message> {
        self.commit_xref_attach_with(i, request, entity, read_reference)
    }

    /// [`Self::commit_xref_attach`] with the reader given, so a test can
    /// give one that panics.
    pub(in crate::app) fn commit_xref_attach_with(
        &mut self,
        i: usize,
        request: XrefAttachRequest,
        entity: document::EntityType,
        reader: fn(&str, &std::path::Path) -> crate::io::xref::XrefRead,
    ) -> Task<Message> {
        let host = self.tabs[i].current_path.clone();
        let stem = path_to_block_name(&request.path);
        let (raw_path, base_dir) =
            crate::modules::insert::xattach::xref_read_inputs(&request, host.as_deref());
        let base_dir = match base_dir {
            Some(base_dir) if existing_reference(&self.tabs[i].scene, &stem).is_none() => base_dir,
            _ => {
                self.place_xref_attach(i, request, entity, None);
                return Task::none();
            }
        };
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.command_line.push_info(&format!(
            "Reading {}…",
            crate::entities::underlay::display_path(&raw_path)
        ));
        let tab_id = self.tabs[i].id;
        let generation = self.tabs[i].document_generation;
        crate::app::update::background_task(
            "XATTACH",
            move || reader(&raw_path, &base_dir),
            move |read| {
                Message::Xref(XrefMsg::Attach(XrefAttachMsg::Read(
                    tab_id,
                    generation,
                    Box::new((request, entity, read)),
                )))
            },
        )
    }

    /// The end of the reference's read: the attach is committed in the
    /// drawing it was started for. A result for a drawing that was closed,
    /// replaced or cleared is dropped, and so is one for a drawing that is
    /// not the current one now (`commit_entity_handle` writes to the
    /// current drawing).
    fn finish_xref_attach(
        &mut self,
        tab_id: u64,
        generation: u64,
        request: XrefAttachRequest,
        entity: document::EntityType,
        read: crate::io::xref::XrefRead,
    ) -> Task<Message> {
        let Some(i) = self.import_target(tab_id, generation) else {
            return Task::none();
        };
        if i != self.active_tab {
            self.command_line.push_error(
                "Attach cancelled: a different drawing became current while the reference was read.",
            );
            return Task::none();
        }
        self.place_xref_attach(i, request, entity, Some(read));
        Task::none()
    }

    /// Creates (or reuses) the definition and commits its INSERT — one undo
    /// step for both, so undo leaves no definition behind. With `read`, the
    /// reference's content comes from it, and no file is read here.
    fn place_xref_attach(
        &mut self,
        i: usize,
        request: XrefAttachRequest,
        mut entity: document::EntityType,
        read: Option<crate::io::xref::XrefRead>,
    ) {
        let ignore_units = request.ignore_units;
        let host = self.tabs[i].current_path.clone();
        let read = read.or_else(|| {
            let (path, base) =
                crate::modules::insert::xattach::xref_read_inputs(&request, host.as_deref());
            Some(crate::io::xref::read_xref_file(&path, &base?, None))
        });
        let source_content = read.as_ref().and_then(|r| r.source_content());
        let foreign = source_content.as_ref().is_some_and(|content| {
            content.format() != document::ifccad::IfccadExternalSourceFormat::Dwg
        });
        let extension = host.as_deref().and_then(|path| path.extension()?.to_str());
        let ifccad = ocs_save::is_ifccad_extension(extension.unwrap_or(self.new_drawing_extension()));
        let tab = &mut self.tabs[i];
        let kept = if !foreign || tab.ifccad_session.as_ref().is_some_and(ocs_save::IfccadSession::has_native_context) {
            Ok(())
        } else if ifccad {
            ocs_save::IfccadSession::start(&mut tab.ifccad_session, &tab.scene.session.document)
        } else {
            Err(crate::t!("A DWG or DXF drawing cannot keep this reference. Save the drawing as .ifccad or .ifcx first.").into_owned())
        };
        if let Err(error) = kept {
            self.command_line.push_rejection(&error);
            self.tabs[i].active_cmd = None;
            self.tabs[i].scene.clear_preview_wire();
            self.restore_pre_cmd_tangent();
            return;
        }
        let ifc_attach = crate::io::xref::ifc_slice::is_ifc(std::path::Path::new(&request.path));
        let tracked = matches!(&entity,document::EntityType::Insert(i) if i.common.extended_data.get_record("OPENAEC_IFC_XREF").is_some_and(|r| matches!(r.values.first(),Some(document::xdata::XDataValue::String(v)) if v=="tracked-v1")));
        #[cfg(target_arch="wasm32")]
        let (read, proof) = {
            let mut read=read;
            let proof=read.as_mut().and_then(crate::io::xref::ifc_slice::watch_attachment);
            (read,proof)
        };
        let before = ifc_attach.then(||self.tabs[i].scene.session.document.clone());
        let pending = if ifc_attach { self.push_undo_snapshot(i,"XATTACH"); None }
            else { self.begin_undo(i, "XATTACH", 1, false) };
        let stem = path_to_block_name(&request.path);
        let stem = if crate::io::xref::ifc_slice::is_ifc(std::path::Path::new(&request.path)) {
            let doc = &mut self.tabs[i].scene.session.document;
            crate::io::xref::ifc_slice::ensure_app(doc);
            let taken: Vec<_> = doc.block_records.iter().map(|block| block.name.as_str()).collect();
            crate::modules::insert::xattach::unique_block_name(&stem, &taken)
        } else {
            stem
        };
        let name = crate::modules::insert::xattach::prepare_named_xref_definition_with(
            &mut self.tabs[i].scene,
            &request,
            host.as_deref(),
            &stem,
            read,
        );
        let verified = if tracked {
            let doc = &self.tabs[i].scene.session.document;
            let installed = doc.block_records.get(&name).ok_or_else(||"Missing IFC reference definition".to_owned())
                .and_then(|b| {
                    use crate::io::xref::ifc_slice::continuity::storage;
                    #[cfg(target_arch="wasm32")]
                    {
                        if let Some(receipt) = proof {
                            return receipt.verify(doc,b.handle);
                        }
                        storage::verify_installation(doc,b.handle).map(drop)
                    }
                    #[cfg(not(target_arch="wasm32"))]
                    storage::verify_installation(doc,b.handle)
                });
            match installed {
                Ok(snapshot) => Some(snapshot),
                Err(error) => {
                    crate::io::xref::ifc_slice::continuity::transaction::commit_candidate(&mut self.tabs[i].scene.session.document,before.expect("IFC pre-placement state"));
                    self.discard_last_undo_entry(i);
                    self.command_line.push_error(&error);
                    self.tabs[i].active_cmd=None;
                    self.tabs[i].scene.clear_preview_wire();
                    self.restore_pre_cmd_tangent();
                    return;
                }
            }
        } else {
            None
        };
        if host.is_none() && request.path_type == Pathtype::Relative {
            self.tabs[i].xref_relative_on_save.insert(name.clone());
        }
        if let document::EntityType::Insert(insert) = &mut entity {
            // The entity commit applies INSUNITS using this block definition.
            insert.block_name = name.clone();
        }
        if let Some(content) = source_content {
            let doc = &mut self.tabs[i].scene.session.document;
            if let Some(record) = doc.block_records.get(&name) {
                let handle = record.handle;
                let path = record.xref_path.clone();
                if let Some(guid) = content.fingerprint_guid().filter(|_| {
                    !doc.file_dependencies
                        .iter()
                        .any(|d| d.feature.eq_ignore_ascii_case("Acad:XRef") && d.file_name == path)
                }) {
                    doc.file_dependencies
                        .push(document::acadrust::document::FileDependency {
                            feature: "Acad:XRef".into(),
                            file_name: path,
                            found_path: String::new(),
                            fingerprint_guid: Some(format!("{{{}}}", guid.to_ascii_uppercase())),
                            version_guid: None,
                            timestamp: 0,
                            file_size: 0,
                            affects_graphics: true,
                            reference_count: 1,
                        });
                }
                if let Some(session) = self.tabs[i]
                    .ifccad_session
                    .as_ref()
                    .filter(|s| s.external_source(handle).is_none())
                {
                    if let Err(error) = session.register_external_source(
                        &self.tabs[i].scene.session.document,
                        handle,
                        content,
                    ) {
                        log::error!("{error}");
                    }
                }
            }
        }
        // Resolving merged the reference's layers and linetypes — mirror
        // them into the Layers panel and ribbon dropdowns now (#407).
        self.refresh_layer_panel();
        let _ = self.commit_entity_handle_with_units(entity, !ignore_units);
        #[cfg(target_arch = "wasm32")]
        let _ = verified;
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(verified), Some(base)) = (verified, host.as_deref().and_then(|p| p.parent())) {
            let tab = &mut self.tabs[i];
            tab.ifc_reload_cache.remember_attached(&tab.scene.session.document, base, verified);
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        self.refresh_xref_manager();
        // The new reference must appear in the automation report too, not
        // only in the palette: a status query right after an attach would
        // otherwise answer with the pre-attach snapshot.
        self.refresh_xref_report(i);
    }

    #[cfg(test)]
    pub(super) fn place_ifc_slice(
        &mut self,
        i: usize,
        path: &std::path::Path,
        view: &crate::io::xref::ifc_slice::View,
        read: crate::io::xref::XrefRead,
    ) {
        self.place_ifc_at(i, path, view, read, [0., 0.], 0.);
    }

    pub(super) fn place_ifc_at(
        &mut self,
        i: usize,
        path: &std::path::Path,
        view: &crate::io::xref::ifc_slice::View,
        read: crate::io::xref::XrefRead,
        point: [f64; 2],
        rotation: f64,
    ) {
        let mut insert = document::entities::Insert::new(
            "",
            document::types::Vector3::new(point[0], point[1], 0.),
        );
        insert.rotation = rotation;
        view.set_on_insert(&mut insert);
        let request = XrefAttachRequest {
            path: path.to_string_lossy().into_owned(),
            overlay: false,
            path_type: if cfg!(target_arch = "wasm32") {
                Pathtype::None
            } else {
                Pathtype::Relative
            },
            ignore_units: false,
        };
        let blocks=self.tabs[i].scene.session.document.block_records.iter().count();
        self.place_xref_attach(i, request, document::EntityType::Insert(insert), Some(read));
        if self.tabs[i].scene.session.document.block_records.iter().count()>blocks { self.post_ref_op(i); }
    }

    /// Opens the Attach External Reference dialog for `path`; the file's
    /// units and thumbnail are read off the UI thread.
    pub(in crate::app) fn open_xref_attach_dialog(
        &mut self,
        path: std::path::PathBuf,
    ) -> Task<Message> {
        if crate::io::xref::ifc_slice::is_ifc(&path) {
            return self.read_ifc_slice(&path);
        }
        let i = self.active_tab;
        let existing: Vec<(String, String)> = self.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .filter(|br| br.flags.is_xref || br.flags.is_xref_overlay)
            .map(|br| (br.name.clone(), br.xref_path.clone()))
            .collect();
        let mut state = XrefAttachState::new(existing);
        if let Some(defaults) = &self.xref_ui.xref_attach_defaults {
            state.apply_defaults(defaults);
        }
        let task = self.load_xref_attach_file(&mut state, &path.to_string_lossy());
        self.xref_ui.xref_attach = Some(state);
        self.active_modal = Some(crate::app::ModalKind::XrefAttach);
        task
    }

    /// Fills the dialog from the chosen file: name and the paths shown under
    /// Details at once; the preview and the block unit when the file's read
    /// ends ([`Self::finish_xref_attach_file`]).
    fn load_xref_attach_file(&self, state: &mut XrefAttachState, path: &str) -> Task<Message> {
        self.load_xref_attach_file_with(state, path, read_attach_file)
    }

    /// [`Self::load_xref_attach_file`] with the reader given, so a test can
    /// give one that panics.
    fn load_xref_attach_file_with(
        &self,
        state: &mut XrefAttachState,
        path: &str,
        reader: fn(&str) -> AttachFileRead,
    ) -> Task<Message> {
        state.path = path.to_string();
        state.name = path_to_block_name(path);
        state.found_in = display_path(path);
        state.preview = None;
        state.unit_label = String::new();
        state.unit_factor = String::new();
        self.refresh_xref_attach_saved_path(state);
        #[cfg(target_arch = "wasm32")]
        {
            let _ = reader;
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let worker_path = path.to_string();
            let path = path.to_string();
            crate::app::update::background_task(
                "XATTACH",
                move || reader(&worker_path),
                move |read| Message::Xref(XrefMsg::Attach(XrefAttachMsg::FileRead(Box::new((path, read))))),
            )
        }
    }

    /// The end of the chosen file's read: the window takes the preview and
    /// the block unit, if it is still open on that file.
    fn finish_xref_attach_file(&mut self, path: String, read: AttachFileRead) {
        let host_units = self.tabs[self.active_tab]
            .scene
            .session.document
            .header
            .insertion_units;
        let Some(state) = self.xref_ui.xref_attach.as_mut() else {
            return;
        };
        if state.path != path {
            return;
        }
        let (preview, source_units) = read;
        state.preview = preview;
        state.unit_label =
            crate::t!(crate::app::properties::insunits_name(source_units)).into_owned();
        let factor =
            crate::app::properties::insert_unit_scale(host_units, source_units).unwrap_or(1.0);
        state.unit_factor = crate::app::properties::format_unit_factor(factor);
    }

    fn refresh_xref_attach_saved_path(&self, state: &mut XrefAttachState) {
        let host = self.tabs[self.active_tab].current_path.clone();
        let request = XrefAttachRequest {
            path: state.path.clone(),
            overlay: state.overlay,
            path_type: state.path_type.0,
            ignore_units: state.ignore_units,
        };
        state.saved_path = display_path(&stored_path(&request, host.as_deref()));
    }

    /// Messages of the ATTACH picker and the dialog.
    pub(in crate::app) fn update_xref_attach(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AttachFile(AttachFileMsg::UnderlayAttachPick(kind)) => Task::perform(
                async move {
                    let (title, filter, extensions): (&str, &str, &[&str]) = match kind {
                        document::entities::UnderlayType::Dgn => {
                            ("Select DGN File", "DGN Files", &["dgn"])
                        }
                        _ => ("Select DWF File", "DWF Files", &["dwf", "dwfx"]),
                    };
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!(title).as_ref())
                        .add_filter(crate::t!(filter).as_ref(), extensions)
                        .pick_file()
                        .await;
                    match handle {
                        Some(h) => Ok(crate::sys::handle_path(&h)),
                        None => Err("Cancelled".to_string()),
                    }
                },
                |v0| Message::AttachFile(AttachFileMsg::AttachPickResult(v0)),
            ),
            Message::AttachFile(AttachFileMsg::PointCloudAttachPick) => Task::perform(
                async {
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select Point Cloud File").as_ref())
                        .add_filter(crate::t!("Point Cloud (*.rcp; *.rcs; *.las)").as_ref(), POINT_CLOUD_EXTENSIONS)
                        .add_filter(crate::t!("Point Cloud Project").as_ref(), &["rcp"])
                        .add_filter(crate::t!("Point Cloud Scan").as_ref(), &["rcs"])
                        .add_filter(crate::t!("LAS Point Cloud").as_ref(), &["las"])
                        .pick_file()
                        .await;
                    match handle {
                        Some(h) => Ok(crate::sys::handle_path(&h)),
                        None => Err("Cancelled".to_string()),
                    }
                },
                |v0| Message::AttachFile(AttachFileMsg::AttachPickResult(v0)),
            ),
            Message::AttachFile(AttachFileMsg::AttachPick) => {
                let filters: Vec<_> = ATTACH_FILTERS
                    .iter()
                    .map(|(label, extensions)| {
                        let extensions = match extensions {
                            [] => ocs_save::drawing_extensions(&[]),
                            listed => listed.iter().map(|ext| ext.to_string()).collect(),
                        };
                        (crate::t!(label).to_string(), extensions)
                    })
                    .collect();
                let title = crate::t!("Select Reference File").to_string();
                let index = self.prefs.attach_filter;
                #[cfg(target_arch = "wasm32")]
                return Task::perform(
                    async move {
                        let mut dialog = crate::sys::file_dialog().set_title(title);
                        for (label, extensions) in filters {
                            dialog = dialog.add_filter(label, &extensions);
                        }
                        let handle = dialog.pick_file().await.ok_or("Cancelled".to_string())?;
                        let path = crate::sys::handle_path(&handle);
                        if crate::io::xref::ifc_slice::is_ifc(&path) {
                            crate::io::xref::register_source(
                                &handle.file_name(),
                                std::sync::Arc::new(handle.read().await),
                            );
                        }
                        Ok((path, index))
                    },
                    attach_picked,
                );
                #[cfg(not(target_arch = "wasm32"))]
                Task::perform(
                    async move {
                        crate::sys::pick_file_with_filter(title, filters, index)
                            .await
                            .ok_or_else(|| "Cancelled".to_string())
                    },
                    attach_picked,
                )
            }
            Message::AttachFile(AttachFileMsg::AttachPicked(path, filter)) => {
                // The file type the picker was left on is a profile setting.
                self.prefs.attach_filter = filter;
                self.update_xref_attach(Message::AttachFile(AttachFileMsg::AttachPickResult(Ok(path))))
            }
            Message::AttachFile(AttachFileMsg::AttachPickResult(Ok(path))) => {
                self.save_config();
                let mut ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                // Any file picked under "All DGN Files" is a DGN.
                let known = ["pdf", "dwf", "dwfx", "dgn", "ifc"];
                if self.prefs.attach_filter == ALL_DGN_FILTER
                    && !ocs_save::is_drawing_path(&path)
                    && !known.contains(&ext.as_str())
                    && !IMAGE_EXTENSIONS.contains(&ext.as_str())
                    && !POINT_CLOUD_EXTENSIONS.contains(&ext.as_str())
                {
                    ext = "dgn".to_string();
                }
                match ext.as_str() {
                    // An underlay file is read off the UI thread, then goes
                    // on to the Attach window.
                    "pdf" | "dwf" | "dwfx" | "dgn" => {
                        let kind = match ext.as_str() {
                            "pdf" => document::entities::UnderlayType::Pdf,
                            "dgn" => document::entities::UnderlayType::Dgn,
                            _ => document::entities::UnderlayType::Dwf,
                        };
                        self.read_underlay_for_attach(kind, &path.to_string_lossy(), true)
                    }
                    // A point cloud is read off the UI thread, then goes on
                    // to the Attach Point Cloud dialog.
                    e if POINT_CLOUD_EXTENSIONS.contains(&e) => {
                        self.read_point_cloud_for_attach(path)
                    }
                    e if IMAGE_EXTENSIONS.contains(&e) => self.read_image_for_attach(path),
                    _ => self.open_xref_attach_dialog(path),
                }
            }
            Message::AttachFile(AttachFileMsg::AttachPickResult(Err(e))) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(format!("ATTACH: {e}").as_ref());
                }
                Task::none()
            }
            Message::Xref(XrefMsg::AttachBrowseResult(Ok(path))) => {
                if crate::io::xref::ifc_slice::is_ifc(&path) {
                    return self.open_xref_attach_dialog(path);
                }
                let Some(mut state) = self.xref_ui.xref_attach.take() else {
                    return Task::none();
                };
                let task = self.load_xref_attach_file(&mut state, &path.to_string_lossy());
                self.xref_ui.xref_attach = Some(state);
                task
            }
            Message::Xref(XrefMsg::AttachBrowseResult(Err(_))) => Task::none(),
            Message::Xref(XrefMsg::Attach(XrefAttachMsg::FileRead(read))) => {
                let (path, read) = *read;
                self.finish_xref_attach_file(path, read);
                Task::none()
            }
            Message::Xref(XrefMsg::Attach(edit)) => self.edit_xref_attach(edit),
            _ => Task::none(),
        }
    }

    fn edit_xref_attach(&mut self, edit: XrefAttachMsg) -> Task<Message> {
        if let XrefAttachMsg::Read(tab_id, generation, read) = edit {
            let (request, entity, read) = *read;
            return self.finish_xref_attach(tab_id, generation, request, entity, read);
        }
        if let XrefAttachMsg::PreviewRead(tab_id, generation, read) = edit {
            let (path, read) = *read;
            return self.finish_xref_preview(tab_id, generation, path, read);
        }
        let Some(mut state) = self.xref_ui.xref_attach.take() else {
            return Task::none();
        };
        let mut task = Task::none();
        match edit {
            // Taken before the window's state, above.
            XrefAttachMsg::Read(..) | XrefAttachMsg::PreviewRead(..) => {}
            XrefAttachMsg::Name(name) => {
                if let Some((_, saved)) = state
                    .existing
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(&name))
                    .cloned()
                {
                    let host = self.tabs[self.active_tab].current_path.clone();
                    let base = host.as_deref().and_then(|h| h.parent());
                    let full =
                        crate::modules::insert::xattach::resolve_xref_store_path(&saved, base);
                    task = self.load_xref_attach_file(&mut state, &full);
                }
            }
            XrefAttachMsg::Browse => {
                task = Task::perform(
                    async {
                        let handle = crate::sys::file_dialog()
                            .set_title(crate::t!("Select Reference File").as_ref())
                            .add_filter(
                                crate::t!("Drawing").as_ref(),
                                &ocs_save::drawing_extensions(&[]),
                            )
                            .add_filter("IFC (*.ifc)", &["ifc", "IFC"])
                            .pick_file()
                            .await;
                        match handle {
                            Some(h) => {
                                let path = crate::sys::handle_path(&h);
                                #[cfg(target_arch = "wasm32")]
                                if crate::io::xref::ifc_slice::is_ifc(&path) {
                                    crate::io::xref::register_source(
                                        &h.file_name(),
                                        std::sync::Arc::new(h.read().await),
                                    );
                                }
                                Ok(path)
                            }
                            None => Err("Cancelled".to_string()),
                        }
                    },
                    |v0| Message::Xref(XrefMsg::AttachBrowseResult(v0)),
                );
            }
            XrefAttachMsg::Overlay(overlay) => state.overlay = overlay,
            XrefAttachMsg::ScaleOnScreen(on) => state.scale_on_screen = on,
            XrefAttachMsg::Scale(axis, value) => {
                if axis == 0 && state.uniform {
                    state.scale = [value.clone(), value.clone(), value];
                } else if let Some(slot) = state.scale.get_mut(axis) {
                    *slot = value;
                }
            }
            XrefAttachMsg::Uniform(on) => {
                state.uniform = on;
                if on {
                    let x = state.scale[0].clone();
                    state.scale = [x.clone(), x.clone(), x];
                }
            }
            XrefAttachMsg::InsertOnScreen(on) => state.insert_on_screen = on,
            XrefAttachMsg::Insert(axis, value) => {
                if let Some(slot) = state.insert.get_mut(axis) {
                    *slot = value;
                }
            }
            XrefAttachMsg::PathType(choice) => {
                state.path_type = choice;
                self.refresh_xref_attach_saved_path(&mut state);
            }
            XrefAttachMsg::IgnoreUnits(on) => state.ignore_units = on,
            XrefAttachMsg::RotationOnScreen(on) => state.rotation_on_screen = on,
            XrefAttachMsg::Rotation(value) => state.rotation = value,
            XrefAttachMsg::Details(on) => state.details = on,
            XrefAttachMsg::Help => {
                self.command_line.push_info(
                    crate::t!("Inserts references to external files such as other drawings, raster images, and underlays.")
                        .as_ref(),
                );
            }
            XrefAttachMsg::Apply => {
                let placement = XrefPlacement {
                    insert: (!state.insert_on_screen)
                        .then(|| state.insert_point())
                        .flatten(),
                    scale: (!state.scale_on_screen)
                        .then(|| state.scale_values())
                        .flatten(),
                    rotation: (!state.rotation_on_screen)
                        .then(|| crate::entities::common::parse_typed_angle(&state.rotation))
                        .flatten()
                        .map(f64::to_degrees),
                };
                let invalid = (!state.insert_on_screen && placement.insert.is_none())
                    || (!state.scale_on_screen && placement.scale.is_none_or(|s| s.contains(&0.0)))
                    || (!state.rotation_on_screen && placement.rotation.is_none());
                if invalid || state.path.is_empty() {
                    self.command_line
                        .push_rejection(crate::t!("Invalid input.").as_ref());
                    self.xref_ui.xref_attach = Some(state);
                    return Task::none();
                }
                let request = XrefAttachRequest {
                    path: state.path.clone(),
                    overlay: state.overlay,
                    path_type: state.path_type.0,
                    ignore_units: state.ignore_units,
                };
                self.xref_ui.xref_attach_defaults = Some(state.defaults());
                self.active_modal = None;
                let i = self.active_tab;
                return self.start_xref_attach(i, request, placement, "XATTACH");
            }
            // Taken in `update_xref_attach`, before this.
            XrefAttachMsg::FileRead(..) => {}
        }
        self.xref_ui.xref_attach = Some(state);
        task
    }
}

/// What the placement ghost's read gives: a file's model-space objects
/// and units.
type PreviewReader = fn(&str) -> crate::ui::window::xref_attach::XrefPreviewRead;

/// The model-space objects and units of the drawing at `path`, for the
/// placement ghost: none when it cannot be read or holds too many objects
/// for a ghost. It reads the file, so it runs on a worker.
fn read_preview(path: &str) -> crate::ui::window::xref_attach::XrefPreviewRead {
    #[cfg(not(target_arch = "wasm32"))]
    {
        // ponytail: a huge reference skips the ghost; cap by entity count.
        const MAX_PREVIEW_ENTITIES: usize = 20_000;
        let source = crate::io::load_file(std::path::Path::new(path)).ok()?;
        let owner = source.header.model_space_block_handle;
        let entities: Vec<document::EntityType> = source
            .entities()
            .filter(|e| e.common().owner_handle == owner)
            .filter(|e| {
                !matches!(
                    e,
                    document::EntityType::Block(_) | document::EntityType::BlockEnd(_)
                )
            })
            .take(MAX_PREVIEW_ENTITIES + 1)
            .cloned()
            .collect();
        (entities.len() <= MAX_PREVIEW_ENTITIES)
            .then_some((entities, source.header.insertion_units))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        None
    }
}

/// The read of a reference's file for its attach, on a worker.
fn read_reference(raw_path: &str, base_dir: &std::path::Path) -> crate::io::xref::XrefRead {
    crate::io::xref::read_xref_file(raw_path, base_dir, None)
}

#[cfg(test)]
mod xref_attach_read_tests {
    use crate::ui::messages::TabMsg;
    use super::*;
    use glam::DVec3;

    /// An app with a saved source drawing (one line) and a new host drawing
    /// as the current tab; the source's path.
    fn source_and_host(stem: &str) -> (OpenCADStudio, String) {
        let dir =
            std::env::temp_dir().join(format!("ocs-xattach-read-{stem}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let source = dir.join(format!("{stem}.dwg"));
        let path = source.display().to_string().replace('\\', "/");
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let _ = app.automation_op(&format!(r#"{{"op":"save","path":"{path}"}}"#));
        let _ = app.automation_op(r#"{"op":"new"}"#);
        (app, path)
    }

    /// The request and the INSERT for an attach of `path` at the origin.
    fn attach(path: &str) -> (XrefAttachRequest, document::EntityType) {
        let request = XrefAttachRequest {
            path: path.to_string(),
            overlay: false,
            path_type: Pathtype::Full,
            ignore_units: false,
        };
        let placement = XrefPlacement {
            insert: Some(DVec3::ZERO),
            scale: Some([1.0; 3]),
            rotation: Some(0.0),
        };
        let entity = XAttachCommand::new(request.clone(), placement, "XATTACH")
            .immediate()
            .expect("a placed INSERT");
        (request, entity)
    }

    fn references(app: &OpenCADStudio, i: usize) -> usize {
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .filter(|record| record.flags.is_xref || record.flags.is_xref_overlay)
            .count()
    }

    fn inserts(app: &OpenCADStudio, i: usize) -> usize {
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Insert(_)))
            .count()
    }

    /// #3450 H2: "Ignore block unit" places a source whose header names
    /// another unit at the scale given; without it the unit factor applies.
    #[test]
    fn xref_attach_can_ignore_the_block_unit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("feet.dwg").display().to_string().replace('\\', "/");
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"INSUNITS 2"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let _ = app.automation_op(&format!(r#"{{"op":"save","path":"{path}"}}"#));
        for (ignore_units, expected) in [(false, 0.3048), (true, 1.0)] {
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            let _ = app.automation_op(r#"{"op":"run","cmd":"INSUNITS 6"}"#);
            let (mut request, entity) = attach(&path);
            request.ignore_units = ignore_units;
            app.place_xref_attach(i, request, entity, None);
            let scale = app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .find_map(|entity| match entity {
                    document::EntityType::Insert(insert) => Some(insert.x_scale()),
                    _ => None,
                })
                .expect("the reference is placed");
            assert!((scale - expected).abs() < 1e-9, "ignore {ignore_units}: {scale}");
        }
    }

    #[test]
    fn non_dwg_xref_attach_requires_a_native_host_context() {
        let mut source = document::Document::new();
        source.header.insertion_units = 6;
        source
            .add_entity(document::EntityType::Line(
                document::entities::Line::from_coords(0., 0., 0., 2., 0., 0.),
            ))
            .unwrap();
        let native = document::Ifccad.export_ifccad(&source).unwrap().drawing;
        let json = document::ifccad::encode_ifccad_document(&native).unwrap();
        let dxf = document::DxfWriter::new(&source).write_to_vec().unwrap();
        for (name, bytes) in [
            ("source.ifccad", json.bytes()),
            ("source.dxf", dxf.as_slice()),
        ] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            let (request, entity) = attach(name);
            let read = crate::io::xref::read_source_bytes(name, bytes);
            assert!(read.source_content().is_some());
            app.place_xref_attach(i, request, entity, Some(read));
            assert_eq!(
                references(&app, i),
                0,
                "an untyped CAD host must not lose the source format"
            );
            assert_eq!(inserts(&app, i), 0);
            // The same attachment succeeds in an opened native host, retaining
            // its actual format through the production native save/read route.
            let (loaded, session) = ocs_save::read_ifccad_for_edit(json.bytes()).unwrap();
            app.tabs[i].scene.session.document = loaded.document;
            app.tabs[i].ifccad_session = session;
            let (request, entity) = attach(name);
            let read = crate::io::xref::read_source_bytes(name, bytes);
            let expected = read.source_content().unwrap();
            app.place_xref_attach(i, request, entity, Some(read));
            assert_eq!(references(&app, i), 1);
            assert_eq!(inserts(&app, i), 1);
            let saved = ocs_save::write_external_for_edit(
                &app.tabs[i].scene.document_for_save_with(crate::io::xref::strip_resolved_xref_content),
                ocs_save::external_format("ifccad").unwrap(),
                false,
                app.tabs[i].ifccad_session.as_ref(),
            )
            .unwrap();
            let checked = document::ifccad::load_ifccad_bytes(&saved, Default::default()).unwrap();
            assert_eq!(checked.document().external_sources.len(), 1);
            assert_eq!(checked.document().external_sources[0].source, expected);
        }
    }

    /// A drawing that starts as IFCX takes a reference of any format, before
    /// its first save and right after it, without being opened again.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_ifcx_drawing_takes_an_ifccad_reference_before_and_after_its_first_save() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan.ifcx");
        let source = document::Ifccad.export_ifccad(&document::Document::new()).unwrap().drawing;
        let bytes = document::ifccad::encode_ifccad_document(&source).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.prefs.default_save_format = "IFCX".into();
        app.prefs.default_save_format_chosen = true;
        let i = app.active_tab;
        for name in ["before.ifccad", "after.ifcx"] {
            std::fs::write(folder.path().join(name), bytes.bytes()).unwrap();
            let (request, entity) = attach(name);
            app.place_xref_attach(i, request, entity, Some(crate::io::xref::read_source_bytes(name, bytes.bytes())));
            app.save_tab_synchronously_protected(i, path.clone(), true).unwrap();
        }
        assert_eq!((references(&app, i), inserts(&app, i)), (2, 2));
        let ifccad_sources = || {
            let saved = document::ifccad::load_ifccad_drawing(&std::fs::read(&path).unwrap()).unwrap();
            let ifccad = document::ifccad::IfccadExternalSourceFormat::Ifccad;
            saved.document().external_sources.iter().filter(|source| source.source.format() == ifccad).count()
        };
        assert_eq!(ifccad_sources(), 2);

        // Without a window: opened and saved again, read for a block or a sheet
        // out of it, and not exported to a DWG that would lose the references.
        let mut app = OpenCADStudio::new_for_test();
        let opened = app.automation_op(&serde_json::json!({"op": "open", "path": path}).to_string());
        assert_eq!(opened["ok"], true, "{opened}");
        let saved = app.automation_op(&serde_json::json!({"op": "save", "path": path}).to_string());
        assert_eq!(saved["ok"], true, "{saved}");
        assert_eq!(ifccad_sources(), 2);
        let read = crate::io::load_file(&path).unwrap();
        assert_eq!(read.block_records.iter().filter(|record| record.flags.is_xref).count(), 2);
        let dwg = folder.path().join("plan.dwg");
        assert!(crate::io::save(&read, &dwg).unwrap_err().contains("convert the external source to DWG"));
        assert_eq!(crate::app::export_headless(&path, &dwg, None, false), 1);
        assert!(!dwg.exists());

        // A package holds the drawing in its own format, with the new paths.
        app.automation_op(r#"{"op":"run","cmd":"ARCHIVE"}"#);
        let packed = folder.path().join("plan_archive").join("plan.ifcx");
        assert!(std::fs::read(&packed).unwrap().starts_with(b"{"));
        let packed = crate::io::load_file(&packed).unwrap();
        let mut paths: Vec<_> = packed
            .block_records
            .iter()
            .filter(|record| record.flags.is_xref)
            .map(|record| record.xref_path.as_str())
            .collect();
        paths.sort();
        assert_eq!(paths, ["xref/after.ifcx", "xref/before.ifccad"]);

        let line = format!("SAVEAS {}", folder.path().join("copy").display());
        app.automation_op(&serde_json::json!({"op": "run", "cmd": line}).to_string());
        assert!(folder.path().join("copy.ifcx").exists());
    }

    #[test]
    fn attach_window_reads_native_cbor_source_units() {
        let mut source = document::Document::new();
        source.header.insertion_units = 6;
        let native = document::Ifccad.export_ifccad(&source).unwrap().drawing;
        let bytes = document::ifccad::encode_ifccad_cbor_document(&native).unwrap();
        let path = std::env::temp_dir().join(format!(
            "ocs-xattach-cbor-units-{}.cbor",
            std::process::id()
        ));
        std::fs::write(&path, bytes.bytes()).unwrap();
        let (_, unit) = read_attach_file(path.to_str().unwrap());
        std::fs::remove_file(path).unwrap();
        assert_eq!(unit, 6);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn probe_ifc_attach(app: &mut OpenCADStudio, path: &std::path::Path, storey: usize) -> document::Handle {
        use crate::ui::window::{ifc_plan::IfcPlanMsg, import_dialogs::ImportDialogMsg};
        let before = references(app, app.active_tab);
        let task = app.dispatch_xref_attach(&format!("XATTACH \"{}\"", path.display()), app.active_tab).unwrap();
        app.drive_headless_task(task).unwrap();
        let state = app.dialogs.import_dialogs.ifc_plan.as_ref().expect("IFC slice settings");
        assert!(state.error.is_none(), "{:?}", state.error);
        let choice = state.choices[storey].clone();
        let level = choice.label.clone();
        let select = app.update(Message::ImportDialog(ImportDialogMsg::IfcPlan(IfcPlanMsg::Storey(choice))));
        app.drive_headless_task(select).unwrap();
        let task = app.update(Message::ImportDialog(ImportDialogMsg::IfcPlan(IfcPlanMsg::Import)));
        app.drive_headless_task(task).unwrap();
        if let Some(state) = app.dialogs.import_dialogs.ifc_plan.as_ref() {
            assert!(state.error.is_none(), "{:?}", state.error);
        }
        let doc = &app.tabs[app.active_tab].scene.session.document;
        assert_eq!(references(app, app.active_tab), before + 1);
        let block = doc.block_records.iter().filter(|br| br.flags.is_xref)
            .max_by_key(|br| br.handle.value()).unwrap();
        let count = doc.entities().filter(|e| e.common().owner_handle == block.handle
            && matches!(e, document::EntityType::Line(_))).count();
        assert!(count > 0);
        println!("IFC slice {level}: {count} XREF lines");
        block.handle
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn direct_ifc_xref_attaches_through_xattach_dialog() {
        let (mut app, path) = source_and_host("ifc-slice-ui");
        let ifc = std::path::Path::new(&path).with_extension("ifc");
        std::fs::write(&ifc, crate::ifc_plan::TWO_WALLS_FIXTURE).unwrap();
        let active = app.active_tab;
        app.tabs[active].scene.session.document.header.insertion_units = 6; // metres
        let _ = probe_ifc_attach(&mut app, &ifc, 0);
        assert_eq!(app.active_tab, active);
        assert_eq!(inserts(&app, active), 1);
        let _ = probe_ifc_attach(&mut app, &ifc, 0);
        assert_eq!(inserts(&app, active), 2, "two slices can have independent XREF definitions");
        for entity in app.tabs[active].scene.session.document.entities() {
            if let document::EntityType::Insert(insert) = entity {
                assert_eq!(
                    [insert.x_scale(), insert.y_scale(), insert.z_scale()],
                    [0.001; 3],
                    "an IFC slice in millimetres is converted to metres once",
                );
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn direct_ifc_xref_does_not_attach_after_switching_drawings() {
        use crate::ui::window::{ifc_plan::IfcPlanMsg, import_dialogs::ImportDialogMsg};

        let scratch = tempfile::tempdir().unwrap();
        let ifc = scratch.path().join("two-walls.ifc");
        std::fs::write(&ifc, crate::ifc_plan::TWO_WALLS_FIXTURE).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        let target = app.active_tab;
        let _ = app.update(Message::Tab(TabMsg::New));
        let other = app.active_tab;
        assert_ne!(target, other);
        let _ = app.update(Message::Tab(TabMsg::Switch(target)));

        let task = app.open_xref_attach_dialog(ifc);
        app.drive_headless_task(task).unwrap();
        let task = app.update(Message::ImportDialog(ImportDialogMsg::IfcPlan(
            IfcPlanMsg::Import,
        )));
        assert!(app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap().pending);
        let _ = app.update(Message::Tab(TabMsg::Switch(other)));
        assert_eq!(app.active_tab, other);
        app.drive_headless_task(task).unwrap();
        assert_eq!(references(&app, target), 0);
        assert_eq!(references(&app, other), 0);
    }

    /// The window's unit for a file in `units`, as the window shows it.
    fn unit_label(units: i16) -> String {
        crate::t!(crate::app::properties::insunits_name(units)).into_owned()
    }

    /// A file chosen in the window is read off the UI thread: its name is
    /// shown at once, its unit when the read ends.
    #[test]
    fn the_window_reads_a_chosen_file_on_a_worker() {
        let (mut app, path) = source_and_host("window");
        let units = crate::io::load_file(std::path::Path::new(&path))
            .expect("the source")
            .header
            .insertion_units;
        let _ = app.open_xref_attach_dialog(std::path::PathBuf::from(&path));
        let task = app.update(Message::Xref(XrefMsg::AttachBrowseResult(Ok(
            std::path::PathBuf::from(&path),
        ))));
        let state = app.xref_ui.xref_attach.as_ref().expect("the window");
        assert_eq!(state.name, "window");
        assert_eq!(state.unit_label, "", "no unit during the read");
        app.drive_headless_task(task).expect("the read's task");
        let state = app.xref_ui.xref_attach.as_ref().expect("the window");
        assert_eq!(state.unit_label, unit_label(units));
    }

    /// A read for a file that the window no longer shows is dropped.
    #[test]
    fn the_window_drops_the_read_of_an_earlier_file() {
        let (mut app, first) = source_and_host("window-first");
        let second = first.replace("window-first.dwg", "window-second.dwg");
        std::fs::copy(&first, &second).expect("a second file");
        let first_task = app.open_xref_attach_dialog(std::path::PathBuf::from(&first));
        let second_task = app.update(Message::Xref(XrefMsg::AttachBrowseResult(Ok(
            std::path::PathBuf::from(&second),
        ))));
        app.drive_headless_task(first_task)
            .expect("the first read's task");
        let state = app.xref_ui.xref_attach.as_ref().expect("the window");
        assert_eq!(state.name, "window-second");
        assert_eq!(state.unit_label, "", "the first file's read is dropped");
        app.drive_headless_task(second_task)
            .expect("the second read's task");
        assert_ne!(app.xref_ui.xref_attach.as_ref().expect("the window").unit_label, "");
    }

    /// A reader that panics leaves the window open, without a unit.
    #[test]
    fn a_window_reader_panic_keeps_the_window() {
        let (mut app, path) = source_and_host("window-panics");
        let _ = app.open_xref_attach_dialog(std::path::PathBuf::from(&path));
        let mut state = app.xref_ui.xref_attach.take().expect("the window");
        let task = app.load_xref_attach_file_with(&mut state, &path, |_| panic!("a reader bug"));
        app.xref_ui.xref_attach = Some(state);
        app.drive_headless_task(task).expect("the read's task");
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::XrefAttach));
        assert_eq!(app.xref_ui.xref_attach.as_ref().expect("the window").unit_label, "");
    }

    /// XATTACH with a file, and a drawing picked for ATTACH, open the window
    /// on the file and read it there.
    #[test]
    fn xattach_and_attach_open_the_window_and_read_the_file() {
        let (mut app, path) = source_and_host("typed");
        let units = crate::io::load_file(std::path::Path::new(&path))
            .expect("the source")
            .header
            .insertion_units;
        let i = app.active_tab;
        let typed = app
            .dispatch_xref_attach(&format!("XATTACH \"{path}\""), i)
            .expect("XATTACH is handled");
        app.drive_headless_task(typed).expect("the read's task");
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::XrefAttach));
        assert_eq!(
            app.xref_ui.xref_attach.as_ref().expect("the window").unit_label,
            unit_label(units)
        );

        app.xref_ui.xref_attach = None;
        app.active_modal = None;
        let picked = app.update(Message::AttachFile(AttachFileMsg::AttachPickResult(Ok(std::path::PathBuf::from(
            &path,
        )))));
        app.drive_headless_task(picked).expect("the read's task");
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::XrefAttach));
        assert_eq!(
            app.xref_ui.xref_attach.as_ref().expect("the window").unit_label,
            unit_label(units)
        );
    }

    /// The attach waits for the read: nothing is attached until the worker
    /// ends, then the reference and its INSERT come in one undo step.
    #[test]
    fn the_attach_waits_for_the_read() {
        let (mut app, path) = source_and_host("waits");
        let i = app.active_tab;
        let undo = app.tabs[i].history.undo_stack.len();
        let (request, entity) = attach(&path);
        let task = app.commit_xref_attach(i, request, entity);
        assert_eq!(
            references(&app, i),
            0,
            "nothing is attached during the read"
        );
        assert!(app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.contains("Reading ")));
        app.drive_headless_task(task).expect("the attach's task");
        assert_eq!(references(&app, i), 1);
        assert_eq!(inserts(&app, i), 1);
        app.finish_all_pending_history();
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
    }

    /// A reader that panics gives an error, and nothing is attached.
    #[test]
    fn a_reader_panic_attaches_nothing() {
        let (mut app, path) = source_and_host("panics");
        let i = app.active_tab;
        let (request, entity) = attach(&path);
        let task = app.commit_xref_attach_with(i, request, entity, |_, _| panic!("a reader bug"));
        app.drive_headless_task(task).expect("the attach's task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("XATTACH failed: a reader bug")
        );
        assert_eq!(references(&app, i), 0);
        assert_eq!(inserts(&app, i), 0);
    }

    /// A result for a drawing that was replaced during the read is dropped.
    #[test]
    fn a_result_for_a_replaced_drawing_is_dropped() {
        let (mut app, path) = source_and_host("replaced");
        let i = app.active_tab;
        let (request, entity) = attach(&path);
        let task = app.commit_xref_attach(i, request, entity);
        app.tabs[i].document_generation += 1;
        app.drive_headless_task(task).expect("the attach's task");
        assert_eq!(references(&app, i), 0);
    }

    /// A result for a drawing that is no longer the current one is dropped
    /// with a message: the commit writes to the current drawing.
    #[test]
    fn a_result_for_a_drawing_that_is_not_current_is_dropped() {
        let (mut app, path) = source_and_host("not-current");
        let i = app.active_tab;
        let (request, entity) = attach(&path);
        let task = app.commit_xref_attach(i, request, entity);
        app.push_test_document();
        app.active_tab = app.tabs.len() - 1;
        app.drive_headless_task(task).expect("the attach's task");
        assert_eq!(references(&app, i), 0);
        assert_eq!(references(&app, app.active_tab), 0);
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("Attach cancelled: a different drawing became current while the reference was read.")
        );
    }

    /// The attach merges the worker's read and reads no file itself: a
    /// file that is gone when the read ends still gives its content.
    #[test]
    fn the_attach_merges_the_workers_read() {
        let (mut app, path) = source_and_host("merges");
        let i = app.active_tab;
        let (request, entity) = attach(&path);
        let task = app.commit_xref_attach_with(i, request, entity, |raw_path, base_dir| {
            let read = crate::io::xref::read_xref_file(raw_path, base_dir, None);
            let _ = std::fs::remove_file(raw_path);
            read
        });
        app.drive_headless_task(task).expect("the attach's task");
        let record = app.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .find(|record| record.flags.is_xref)
            .map(|record| record.handle)
            .expect("the reference");
        let content = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| entity.common().owner_handle == record)
            .count();
        assert_eq!(content, 1, "the source's line, from the worker's read");
    }

    /// A reference that is already in the drawing is attached at once,
    /// without a read.
    #[test]
    fn an_existing_reference_is_attached_at_once() {
        let (mut app, path) = source_and_host("existing");
        let i = app.active_tab;
        let (request, entity) = attach(&path);
        let task = app.commit_xref_attach(i, request, entity);
        app.drive_headless_task(task)
            .expect("the first attach's task");
        let (request, entity) = attach(&path);
        let _ = app.commit_xref_attach_with(i, request, entity, |_, _| panic!("no read"));
        assert_eq!(references(&app, i), 1);
        assert_eq!(inserts(&app, i), 2, "the second INSERT is placed at once");
    }

    /// A reference that opening the drawing left out (it is placed nowhere)
    /// gets its content when it is attached again.
    #[test]
    fn an_empty_reference_is_loaded_when_it_is_attached_again() {
        let (mut app, path) = source_and_host("deferred");
        let i = app.active_tab;
        app.tabs[i].current_path = Some(std::path::Path::new(&path).with_file_name("host.dwg"));
        let (request, entity) = attach(&path);
        let mut deferred = document::tables::BlockRecord::new(&path_to_block_name(&path));
        let doc = &mut app.tabs[i].scene.session.document;
        deferred.handle = doc.allocate_handle();
        deferred.flags.is_xref = true;
        deferred.xref_path = path.clone();
        let key = deferred.handle;
        doc.block_records.add(deferred).unwrap();
        let _ = app.commit_xref_attach(i, request, entity);
        let doc = &app.tabs[i].scene.session.document;
        assert!(doc
            .entities()
            .any(|e| matches!(e, document::EntityType::Line(l) if l.common.owner_handle == key)));
    }

    /// The request of an attach of `path` that asks for its insertion point.
    fn on_screen(path: &str) -> XrefAttachRequest {
        XrefAttachRequest {
            path: path.to_string(),
            overlay: false,
            path_type: Pathtype::Full,
            ignore_units: false,
        }
    }

    /// The ghost that the active command shows with the cursor at (5, 5).
    fn ghost(app: &mut OpenCADStudio, i: usize) -> usize {
        app.tabs[i].active_cmd.as_mut().map_or(0, |command| {
            command.on_preview_wires(DVec3::new(5.0, 5.0, 0.0)).len()
        })
    }

    /// The placement ghost of a file is read off the UI thread: the attach
    /// asks for its point at once, without a ghost, and shows the ghost when
    /// the read ends.
    #[test]
    fn the_ghost_comes_when_its_read_ends() {
        let (mut app, path) = source_and_host("ghost");
        let i = app.active_tab;
        let task =
            app.start_xref_attach(i, on_screen(&path), XrefPlacement::on_screen(), "XATTACH");
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "the attach asks for its point"
        );
        assert_eq!(ghost(&mut app, i), 0, "no ghost during the read");
        app.drive_headless_task(task).expect("the ghost's task");
        assert!(ghost(&mut app, i) > 0, "the ghost after the read");
    }

    /// The ghost is drawn in the drawing's units: a 10-unit line of a
    /// reference in metres is 10,000 long in a drawing in millimetres.
    #[test]
    fn the_ghost_is_scaled_to_the_drawing_units() {
        let dir =
            std::env::temp_dir().join(format!("ocs-xattach-read-units-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir
            .join("metres.dwg")
            .display()
            .to_string()
            .replace('\\', "/");
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"INSUNITS 6"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let _ = app.automation_op(&format!(r#"{{"op":"save","path":"{path}"}}"#));
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"INSUNITS 4"}"#);
        let i = app.active_tab;
        assert_eq!(app.tabs[i].scene.session.document.header.insertion_units, 4);
        let task =
            app.start_xref_attach(i, on_screen(&path), XrefPlacement::on_screen(), "XATTACH");
        app.drive_headless_task(task).expect("the ghost's task");
        let wires = app.tabs[i]
            .active_cmd
            .as_mut()
            .expect("the attach")
            .on_preview_wires(DVec3::new(5.0, 5.0, 0.0));
        let xs: Vec<f32> = wires
            .iter()
            .flat_map(|wire| wire.geom.points.iter().map(|p| p[0]))
            .filter(|x| x.is_finite())
            .collect();
        let length = xs.iter().cloned().fold(f32::MIN, f32::max)
            - xs.iter().cloned().fold(f32::MAX, f32::min);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            (length - 10_000.0).abs() < 1.0,
            "the ghost is {length} long"
        );
    }

    /// A ghost reader that panics leaves the attach at its point prompt,
    /// without a ghost.
    #[test]
    fn a_ghost_reader_panic_keeps_the_attach() {
        let (mut app, path) = source_and_host("ghost-panics");
        let i = app.active_tab;
        let task = app.start_xref_attach_with(
            i,
            on_screen(&path),
            XrefPlacement::on_screen(),
            "XATTACH",
            |_| panic!("a reader bug"),
        );
        app.drive_headless_task(task).expect("the ghost's task");
        assert!(app.tabs[i].active_cmd.is_some(), "the attach goes on");
        assert_eq!(ghost(&mut app, i), 0);
    }

    /// A ghost read for a file that the active attach does not wait for is
    /// dropped: the attach that was cancelled does not give its ghost to
    /// the next one.
    #[test]
    fn a_ghost_for_another_attach_is_dropped() {
        let (mut app, first) = source_and_host("ghost-first");
        // An empty second drawing, saved from a tab of its own; then a new
        // host.
        let second = first.replace("ghost-first.dwg", "ghost-second.dwg");
        let _ = app.automation_op(&format!(r#"{{"op":"save","path":"{second}"}}"#));
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let first_task =
            app.start_xref_attach(i, on_screen(&first), XrefPlacement::on_screen(), "XATTACH");
        app.tabs[i].active_cmd = None;
        let second_task =
            app.start_xref_attach(i, on_screen(&second), XrefPlacement::on_screen(), "XATTACH");
        app.drive_headless_task(first_task)
            .expect("the first ghost's task");
        assert_eq!(ghost(&mut app, i), 0, "the first file's ghost is dropped");
        app.drive_headless_task(second_task)
            .expect("the second ghost's task");
        assert_eq!(ghost(&mut app, i), 0, "the second file is empty");
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 160,
    dispatch: |app, cmd, i| app.dispatch_xref_attach(cmd, i),
});
