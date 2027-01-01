use super::*;
use crate::ui::window::wblock::WblockMsg;
use crate::ui::messages::PdfMsg;
use crate::ui::messages::FileOpenMsg;
use crate::command::result::DocumentEdit;
use crate::ui::messages::AttachFileMsg;

mod xref_command;

// App methods are emitted with OpenCADStudio's codegen unit. On Wasm, a
// library archive can otherwise omit this separate unit's inventory records
// and the private handlers they retain. Keep the unit linked, without changing
// dispatch tables, profiles or constructor invocation.
#[cfg(target_arch = "wasm32")]
#[inline(never)]
pub(super) fn retain_web_registrations() {
    std::hint::black_box(());
}

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["ERSTATE"]));

/// The symbol-kind words `XBIND` accepts.
/// The source of the reference named `name`, resolved against `base_dir`;
/// `Err` keeps the message honest for the command line.
fn xref_source_path(
    doc: &document::Document,
    name: &str,
    base_dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let Some(record) = doc.block_records.get(name) else {
        return Err(format!("XOPEN: no definition for \"{name}\"."));
    };
    if !record.flags.is_xref && !record.flags.is_xref_overlay {
        return Err("XOPEN: select an external reference (xref) to open.".to_string());
    }
    let raw = &record.xref_path;
    if raw.is_empty() {
        return Err(format!(
            "XOPEN: \"{}\" is not a reference to a file.",
            record.name
        ));
    }
    crate::io::xref::resolve_path(raw, base_dir)
        .ok_or_else(|| format!("XOPEN: cannot find \"{raw}\". The reference is missing."))
}

fn xbind_kind(word: &str) -> Option<crate::io::xref::XbindKind> {
    use crate::io::xref::XbindKind;
    match word.to_ascii_uppercase().as_str() {
        "LAYER" | "LAYERS" | "LA" => Some(XbindKind::Layer),
        "BLOCK" | "BLOCKS" | "B" => Some(XbindKind::Block),
        "LTYPE" | "LINETYPE" | "LTYPES" | "LT" => Some(XbindKind::Linetype),
        "STYLE" | "STYLES" | "TEXTSTYLE" | "TEXT" => Some(XbindKind::TextStyle),
        "DIMSTYLE" | "DIMSTYLES" | "DIM" => Some(XbindKind::DimStyle),
        _ => None,
    }
}

impl OpenCADStudio {
    /// Shared per-reference status reporting for XRELOAD and XREF Reload.
    /// Extracted verbatim from the XRELOAD arm — no behavior change.
    pub(in crate::app) fn report_xref_status(&mut self, info: &crate::io::xref::XrefInfo) {
        let is_ifc=crate::io::xref::ifc_slice::is_ifc(std::path::Path::new(&info.path));
        if is_ifc && info.diagnostics.iter().any(|d|d==crate::io::xref::ifc_slice::METHOD_CHOICE_REQUIRED) {
            self.command_line.push_info(&crate::tr!("ifc-xref","choose-first",name=info.name.clone()));
            return;
        }
        match info.status {
            crate::io::xref::XrefStatus::Loaded => {
                self.command_line
                    .push_output(crate::tf!("XREF  Reloaded \"{}\"", info.name).as_ref());
                if info.other_drawing {
                    self.command_line.push_warning(
                        crate::tf!(
                            "XREF  \"{}\" now loads a different drawing ({})",
                            info.name,
                            info.path
                        )
                        .as_ref(),
                    );
                }
            }
            crate::io::xref::XrefStatus::Recovered => {
                self.command_line.push_error(
                    crate::tf!("XREF  Reloaded with repairs: \"{}\"", info.name).as_ref(),
                );
            }
            crate::io::xref::XrefStatus::NotFound => {
                self.command_line.push_error(
                    crate::tf!("XREF  Not found: \"{}\" ({})", info.name, info.path).as_ref(),
                );
            }
            crate::io::xref::XrefStatus::Failed => {
                self.command_line.push_error(
                    crate::tf!("XREF  Reload failed: \"{}\" ({})", info.name, info.path).as_ref(),
                );
            }
            crate::io::xref::XrefStatus::Deferred => {},
            crate::io::xref::XrefStatus::Unloaded => {
                self.command_line
                    .push_info(crate::tf!("XREF  Unloaded (skipped): \"{}\"", info.name).as_ref());
            }
        }
        if is_ifc && !info.diagnostics.is_empty() {
            let dimension_count=self.tabs[self.active_tab].scene.session.document.block_records.get(&info.name)
                .map_or(0,|b|crate::io::xref::ifc_slice::unresolved_dimensions(&self.tabs[self.active_tab].scene.session.document,Some(b.handle)).len());
            if dimension_count>0 {
                self.command_line.push_warning(&crate::tr!("ifc-xref","need-repair",count=dimension_count as i64));
            }
            if info.diagnostics.iter().any(|d|!d.starts_with("IFC XREF:")) {
                self.command_line.push_warning(&crate::tr!("ifc-xref","source-warnings"));
            }
        }
    }

    /// A clipboard text's hash, line ends aside: Windows hands text back
    /// with CRLF.
    pub(in crate::app) fn clipboard_text_hash(text: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for c in text.chars().filter(|&c| c != '\r') {
            c.hash(&mut hasher);
        }
        hasher.finish()
    }

    /// The selection as SVG on the system clipboard, so other programs
    /// paste it as editable paths; OCS itself pastes from its own copy.
    pub(in crate::app) fn copy_svg_to_system_clipboard(
        &mut self,
        i: usize,
        handles: &[document::Handle],
    ) -> Task<Message> {
        let strokes = crate::output::svg_clipboard::selection_strokes(&self.tabs[i].scene, handles);
        let Some(svg) = crate::output::svg_clipboard::strokes_svg(&strokes) else {
            return self.mark_own_copy();
        };
        self.copied.system_clipboard_hash = Some(Self::clipboard_text_hash(&svg));
        #[cfg(target_arch = "wasm32")]
        {
            crate::sys::write_clipboard_text(&svg);
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            // Where the platform has a registered SVG format, the markup
            // goes there, never as text (#4974); drawing programs read it
            // from there (#2018); on Windows a metafile goes with it
            // (#3431). Elsewhere nothing is written, and a paste here takes
            // the drawing's own copy whatever text the clipboard holds.
            // On Windows the copy also goes on as a drawing, the format
            // other CAD programs paste objects from (#5387).
            #[cfg(target_os = "windows")]
            let dwg = self.write_clipboard_dwg(i, handles);
            #[cfg(not(target_os = "windows"))]
            let dwg: Option<std::path::PathBuf> = None;
            if !crate::sys::clipboard_svg::write(&svg, &strokes, dwg.as_deref()) {
                self.copied.system_clipboard_hash = None;
            }
            self.mark_own_copy()
        }
    }

    /// `handles` written to a temporary DWG, as WBLOCK writes them: their
    /// own coordinates, layers and units. Its path is remembered, so a
    /// paste here does not read the copy back as another program's.
    #[cfg(target_os = "windows")]
    fn write_clipboard_dwg(&self, i: usize, handles: &[document::Handle]) -> Option<std::path::PathBuf> {
        let document = &self.tabs[i].scene.session.document;
        let extracted = crate::modules::insert::wblock::extract_entities_to_doc(document, handles).ok()?;
        let path = crate::sys::clipboard_dwg::next_path()?;
        crate::io::save_as_version(&extracted, &path, document::DxfVersion::AC1032).ok()?;
        crate::sys::clipboard_dwg::remember(&path);
        Some(path)
    }

    /// Objects another program copied as a drawing (`AutoCAD.rNN`, #5387, #5398)
    /// become the drawing's own copy, so a paste places them as objects:
    /// the model space of that drawing, based at its lower-left corner.
    /// `false` when the clipboard holds no such drawing, or one already
    /// taken in.
    pub(in crate::app) fn adopt_foreign_dwg_clipboard(&mut self) -> bool {
        let Some(path) = crate::sys::clipboard_dwg::foreign() else {
            return false;
        };
        crate::sys::clipboard_dwg::remember(&path);
        let Ok(source) = crate::io::load_file(&path) else {
            return false;
        };
        let handles = crate::modules::insert::wblock::model_space_handles(&source);
        let (entities, mut deps) = super::super::command_driver::copy_to_clipboard_kernel(&source, &handles);
        super::super::command_driver::clipboard::keep_parametric_source(&source, &entities, &mut deps);
        if entities.is_empty() {
            return false;
        }
        let base = crate::scene::bounds::entities_bounds(&source, &handles)
            .map_or(glam::DVec3::ZERO, |bounds| {
                glam::DVec3::new(bounds.min.x, bounds.min.y, bounds.min.z)
            });
        self.copied.clipboard_base = base;
        self.copied.clipboard_ucs = None;
        self.copied.clipboard = entities;
        self.copied.clipboard_deps = deps;
        self.copied.clipboard_source_tab = None;
        self.copied.system_clipboard_hash = None;
        self.copied.own_copy = crate::app::system_clipboard::OwnCopy::now();
        self.copied.table_cells = None;
        true
    }

    /// The copied objects as the wires a paste shows at the cursor, turned
    /// about their base point.
    fn clipboard_wires(
        &self,
        i: usize,
        turn: Option<(glam::DVec3, f64)>,
    ) -> Vec<crate::scene::model::wire_model::WireModel> {
        let wires = self.tabs[i].scene.wires_for_entities(&self.copied.clipboard);
        let Some((axis, angle)) = turn else { return wires };
        let base = self.copied.clipboard_base;
        wires.iter().map(|wire| wire.rotated_about_axis(base, axis, angle)).collect()
    }

    pub(in crate::app) fn copy_entities_to_clipboard(
        &mut self,
        i: usize,
        handles: &[document::Handle],
        base: glam::DVec3,
    ) -> usize {
        // Pasted objects draw in the order they arrive.
        let document = &self.tabs[i].scene.session.document;
        let handles = ocs_session::copy_entities::in_drawing_order(document, handles);
        // Clone + dep-capture live in the shared kernel; storage stays here.
        let (entities, mut deps) = super::super::command_driver::copy_to_clipboard_kernel(
            document,
            &handles,
        );
        super::super::command_driver::clipboard::keep_parametric_source(document, &entities, &mut deps);
        let count = entities.len();
        let plain: Vec<String> = deps
            .blocks
            .iter()
            .filter(|block| block.graph.is_none() && document.is_dynamic_block(block.source))
            .map(|block| block.name.clone())
            .collect();
        for name in plain {
            self.command_line.push_warning(
                crate::tf!("Block \"{}\" is copied without its dynamic parameters: they hold data that cannot be copied.", name).as_ref(),
            );
        }
        self.copied.clipboard_base = base;
        self.copied.clipboard_ucs = Some(self.tabs[i].ucs_xform());
        self.copied.clipboard = entities;
        self.copied.clipboard_deps = deps;
        self.copied.clipboard_source_tab = self.tabs.get(i).map(|tab| tab.id);
        self.copied.system_clipboard_hash = None;
        self.copied.own_copy = crate::app::system_clipboard::OwnCopy::now();
        self.copied.table_cells = None;
        count
    }

    /// The selected objects a clipboard command takes; a cut leaves out
    /// those on locked layers, as it cannot erase them.
    fn clipboard_selection(&self, i: usize, cut: bool) -> Vec<document::Handle> {
        let scene = &self.tabs[i].scene;
        scene
            .selected_entities()
            .into_iter()
            .map(|(handle, _)| handle)
            .filter(|handle| !cut || !scene.is_layer_locked(*handle))
            .collect()
    }

    /// Copy `handles` to the clipboard with `base`, then erase them, as one
    /// undo step named `label`. Returns the count copied and the task that
    /// puts their picture on the system clipboard.
    fn cut_entities_to_clipboard(
        &mut self,
        i: usize,
        handles: &[document::Handle],
        base: glam::DVec3,
        label: &'static str,
    ) -> (usize, Task<Message>) {
        let count = self.copy_entities_to_clipboard(i, handles, base);
        let svg = self.copy_svg_to_system_clipboard(i, handles);
        self.push_undo_snapshot(i, label);
        self.tabs[i].scene.erase_entities(handles);
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].dirty = true;
        self.refresh_properties();
        (count, svg)
    }

    pub(in crate::app) fn commit_block_definition(&mut self, redefine: bool) -> Task<Message> {
        let Some(state) = self.block_dialogs.block_definition.take() else {
            self.active_modal = None;
            return Task::none();
        };
        self.active_modal = None;
        {
            let mut remembered = crate::modules::insert::block_cmdline::defaults();
            remembered.base_on_screen = state.base_point_specify_onscreen;
            remembered.objects_on_screen = state.objects_specify_onscreen;
            remembered.mode = state.object_mode;
            remembered.allow_exploding = state.allow_exploding;
            remembered.open_in_editor = state.open_in_editor;
        }
        self.absorb_command_settings();
        self.block_dialogs.block_definition_open_editor =
            state.open_in_editor.then(|| state.name.trim().to_string());
        self.persist_settings_if_changed();
        let i = self.active_tab;
        let base_point = state.parse_base_point();
        let ucs = self.tabs[i].ucs_xform();
        let world_to_block = ucs.to_ucs_transform_at(base_point);
        let block_to_world = ucs.to_wcs_transform_at(base_point);
        let options = crate::scene::CreateBlockOptions {
            name: state.name.trim().to_string(),
            handles: state.selected_handles,
            base_point,
            world_to_block,
            block_to_world,
            mode: state.object_mode,
            annotative: state.annotative,
            match_orientation: state.match_orientation,
            scale_uniformly: state.scale_uniformly,
            allow_exploding: state.allow_exploding,
            unit: state.unit,
            description: state.description.trim().to_string(),
            hyperlink_url: state.hyperlink_url.trim().to_string(),
            hyperlink_desc: state.hyperlink_desc.trim().to_string(),
            redefine,
        };

        if state.base_point_specify_onscreen || state.objects_specify_onscreen {
            let cmd = crate::modules::insert::create_block::BlockOnScreenCommand::new(
                options,
                ucs,
                state.base_point_specify_onscreen,
                state.objects_specify_onscreen,
            );
            self.command_line.push_info(&cmd.prompt());
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            Task::none()
        } else {
            self.apply_cmd_result(crate::command::CmdResult::Edit(DocumentEdit::CreateBlockWithOptions {
                options: Box::new(options),
            }))
        }
    }

    /// PASTESPEC with the formats on hand: the copied objects, and `text`,
    /// `link` and `picture` from the system clipboard once it has been read.
    /// Text in rows of cells is also a table, in the current table style at
    /// the column width TABLE uses; `link` names the file those cells were
    /// copied from.
    pub(in crate::app) fn paste_special_command(
        &self,
        i: usize,
        text: Option<&str>,
        link: Option<crate::sys::clipboard_link::SourceLink>,
        picture: Option<crate::io::ole_embed::EmbeddedImage>,
    ) -> Box<dyn CadCommand> {
        use crate::modules::draw::clipboard::pastespec;
        let document = &self.tabs[i].scene.session.document;
        let defaults = crate::scene::creation_style::current_text_defaults(document);
        let table = text
            .and_then(pastespec::grid_cells)
            .map(|cells| crate::app::annotation_data::pasted_table(document, &cells));
        Box::new(pastespec::PasteSpecCommand::new(
            !self.copied.clipboard.is_empty(),
            text,
            table,
            link,
            picture,
            defaults.style_name,
            defaults.height,
        ))
    }

    /// Draw the selected objects, or else the existing definition the name
    /// picks, in the Block Definition dialog's name card.
    pub(in crate::app) fn refresh_block_definition_preview(&mut self) {
        let scene = &self.tabs[self.active_tab].scene;
        let Some(state) = self.block_dialogs.block_definition.as_mut() else {
            return;
        };
        state.preview = if state.selected_handles.is_empty() {
            let name = state.name.trim();
            state
                .existing_names
                .iter()
                .find(|existing| existing.eq_ignore_ascii_case(name))
                .map(|existing| scene.block_preview_wires(existing))
                .unwrap_or_default()
        } else {
            state.empty_prompt = false;
            let mut wires = Vec::new();
            for handle in &state.selected_handles {
                match scene.session.document.get_entity(*handle) {
                    // A reference is drawn from its definition, placed by the
                    // reference's transform.
                    Some(document::EntityType::Insert(insert)) => {
                        let base = crate::scene::render_graph::block_base_point(
                            &scene.session.document,
                            &insert.block_name,
                        );
                        let xform =
                            crate::scene::render_graph::insert_transform_with_base(insert, base);
                        for mut wire in scene.block_preview_wires(&insert.block_name) {
                            for p in &mut wire.points {
                                if p.iter().all(|v| v.is_finite()) {
                                    let q = xform.apply(document::types::Vector3::new(
                                        f64::from(p[0]),
                                        f64::from(p[1]),
                                        f64::from(p[2]),
                                    ));
                                    *p = [q.x as f32, q.y as f32, q.z as f32];
                                }
                            }
                            wires.push(wire);
                        }
                    }
                    Some(entity) => {
                        wires.extend(scene.wires_for_entities(std::slice::from_ref(entity)))
                    }
                    None => {}
                }
            }
            wires
        };
    }

    /// ERSTATE (read only): whether the panel is open.
    fn dispatch_erstate(&mut self, cmd: &str) -> Option<Task<Message>> {
        let name = cmd.strip_prefix("SETVAR ").unwrap_or(cmd).split_whitespace().next()?;
        if !name.eq_ignore_ascii_case("ERSTATE") {
            return None;
        }
        self.command_line.push_output(&format!(
            "ERSTATE = {} (read only)",
            u8::from(self.panels_shown.show_external_references)
        ));
        Some(self.finish_dispatch(cmd))
    }
}

/// PDFATTACH picks the file; -PDFATTACH asks for it on the command line. A
/// path after either names the file at once.
fn start_pdfattach(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let rest = words_after_verb(command_text);
    if !command_text.starts_with('-') && rest.is_empty() && crate::sys::file_dia() {
        return Some(Task::done(Message::Pdf(PdfMsg::AttachPick)));
    }
    let insunits = app.tabs[i].scene.session.document.header.insertion_units;
    let mut command =
        crate::modules::insert::pdf_attach::PdfAttachCommand::new(insunits);
    if !rest.is_empty() {
        if let Some(crate::command::CmdResult::ReportError(message)) =
            command.on_text_input(rest)
        {
            app.command_line.push_rejection(&message);
        }
    }
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PDFATTACH", "-PDFATTACH"],
    start_pdfattach
));

// With words after the name, in any letter case.
inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| {
        let verb = cmd.split_whitespace().next().unwrap_or_default();
        verb.trim_start_matches('-').eq_ignore_ascii_case("PDFATTACH")
    },
    start: start_pdfattach,
});

fn start_copyclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // MText editor open: Ctrl+C copies its selected text, not the
    // drawing's entities.
    if app.mtext_editor.as_ref().is_some_and(|e| e.show_preview) {
        return match app.mtext_selected_text() {
            Some(text) => {
                app.command_line.push_info(
                    crate::t!("Copied selected text to clipboard.").as_ref(),
                );
                Some(crate::sys::clipboard_write(text))
            }
            None => Some(Task::none()),
        };
    }
    // Picked table cells are copied, not the table they are in.
    if let Some(task) = app.copy_table_cells(i) {
        return Some(task);
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("COPYCLIP");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let base = super::super::helpers::entities_lower_left_in_ucs(
            &app.tabs[i].scene.session.document,
            &handles,
            &app.tabs[i].ucs_xform(),
        );
        let count = app.copy_entities_to_clipboard(i, &handles, base);
        app.command_line
            .push_info(crate::tf!("{} object(s) copied to clipboard.", count).as_ref());
        return Some(app.copy_svg_to_system_clipboard(i, &handles));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["COPYCLIP"],
    start_copyclip
));

/// COPYBASE — copy the selection to the clipboard with a picked base
/// point (vs COPYCLIP, which uses the selection's lower-left corner).
fn start_copybase(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("COPYBASE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::clipboard::copy_base::CopyBaseCommand;
        let cmd = CopyBaseCommand::new();
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["COPYBASE"],
    start_copybase
));

fn start_cutclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if let Some(task) = app.cut_table_cells(i) {
        return Some(task);
    }
    let handles = app.clipboard_selection(i, true);
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("CUTCLIP");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let base = super::super::helpers::entities_lower_left_in_ucs(
            &app.tabs[i].scene.session.document,
            &handles,
            &app.tabs[i].ucs_xform(),
        );
        let (count, svg) = app.cut_entities_to_clipboard(i, &handles, base, "CUTCLIP");
        app.command_line
            .push_info(crate::tf!("{} object(s) cut to clipboard.", count).as_ref());
        return Some(svg);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CUTCLIP"],
    start_cutclip
));

/// ARRAYEDIT — edit an associative array; a preselected one skips
/// the pick.
fn start_arrayedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::arrayedit::ArrayEditCommand;
    let selected = app.tabs[i].scene.selected_handles_in_order();
    let array = match selected.as_slice() {
        [handle] => Some(*handle),
        _ => None,
    };
    app.tabs[i].scene.session.deselect_all();
    let command = ArrayEditCommand::new(array, &app.tabs[i].scene.session.document);
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYEDIT"],
    start_arrayedit
));

/// PASTESPEC — offer the copied objects now; the system clipboard's
/// text and picture join the formats once read
/// (|v0, v1, v2| Message::Clipboard(ClipboardMsg::PasteSpecial(v0, v1, v2))), and the prompt that lists them is
/// shown then.
fn start_pastespec(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    // Objects another program copied as a drawing are offered as Objects
    // (#5398).
    app.adopt_foreign_dwg_clipboard();
    let command = crate::modules::draw::clipboard::pastespec::PasteSpecCommand::reading(
        !app.copied.clipboard.is_empty(),
    );
    app.reset_command_start_state(i);
    app.tabs[i].active_cmd = Some(Box::new(command));
    app.push_ucs_to_cmd(i);
    app.sync_dyn_fields();
    let started = app.focus_cmd_input();
    let read = app.read_system_clipboard_formats();
    Some(Task::batch([started, read]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PASTESPEC"],
    start_pastespec
));

/// PASTEORIG — paste at the entities' original coordinates (no pick).
fn start_pasteorig(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.copied.clipboard.is_empty() {
        app.command_line
            .push_error(crate::t!("PASTEORIG: clipboard is empty.").as_ref());
    } else {
        let count = app.copied.clipboard.len();
        app.push_undo_snapshot(i, "PASTEORIG");
        // No transform: entities keep their original coordinates.
        let _ = app.finalize_paste(i, None);
        app.tabs[i].dirty = true;
        app.refresh_layer_panel();
        app.refresh_properties();
        app.command_line.push_output(
            crate::tf!(
                "PASTEORIG: {} object(s) pasted at original coordinates.",
                count
            )
            .as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PASTEORIG"],
    start_pasteorig
));

/// PASTEBLOCK — wrap the clipboard contents in a new block definition
/// and place one insert of it at the clipboard's original location.
fn start_pasteblock(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.copied.clipboard.is_empty() {
        app.command_line
            .push_error(crate::t!("PASTEBLOCK: clipboard is empty.").as_ref());
    } else {
        app.push_undo_snapshot(i, "PASTEBLOCK");
        ocs_session::clipboard::anonymous::free_names(
            &app.tabs[i].scene.session.document,
            &mut app.copied.clipboard_deps,
            &mut app.copied.clipboard,
        );
        app.merge_clipboard_deps(i);
        // Recreate any block definition the clipboard's INSERTs
        // reference, so nested blocks inside the new wrapper block
        // don't render empty (#135 / #158), and the multileader
        // styles the wrapped multileaders point at.
        let mleaders = app.merge_clipboard_blocks(i);
        // Recreate each entity's xdictionary graph (XCLIP filters)
        // and stamp the new root onto the wrapped entity, so the
        // block's nested insert keeps its clip. (#xclip-paste)
        let deps = app.copied.clipboard_deps.clone();
        let (ext_roots, mut toolset_copies) = app.recreate_clipboard_ext_roots(i, &deps.ext_objects);
        let name = app.unique_block_name("Block");
        let base = app.copied.clipboard_base;
        let mut entities = app.copied.clipboard.clone();
        for entity in &mut entities {
            super::super::command_driver::clipboard::remap_mleader(entity, &mleaders);
        }
        super::super::command_driver::clipboard::adopt_definitions(
            &mut app.tabs[i].scene.session.document,
            &deps,
            &mut entities,
        );
        for (&idx, &root) in &ext_roots {
            if let Some(e) = entities.get_mut(idx) {
                e.common_mut().xdictionary_handle = Some(root);
            }
        }
        // The block has the axes of the UCS the objects were copied in, as
        // BLOCK gives it; its reference is placed along the current one.
        let source = app.copied.clipboard_ucs.unwrap_or_else(|| app.tabs[i].ucs_xform());
        let turn = source.turn_to(&crate::app::helpers::UcsXform::identity());
        let local = match turn {
            Some(_) => crate::command::EntityTransform::Affine(source.to_ucs_transform_at(base)),
            None => crate::command::EntityTransform::Translate(-base),
        };
        match app.tabs[i]
            .scene
            .define_block_from_owned_entities_unbumped(entities, &name, &local)
        {
            Ok((br_handle, entity_handles)) => {
                let remaps: Vec<_> = ext_roots
                    .iter()
                    .filter_map(|(&idx, &root)| {
                        Some((
                            root,
                            app.copied.clipboard.get(idx)?.common().handle,
                            *entity_handles.get(idx)?,
                        ))
                    })
                    .collect();
                let members = app
                    .copied
                    .clipboard
                    .iter()
                    .map(|entity| entity.common().handle)
                    .zip(entity_handles.iter().copied())
                    .collect();
                let scene = &mut app.tabs[i].scene;
                ocs_session::copy_fixups::remap_leader_annotations(
                    &mut scene.session.document,
                    &members,
                );
                crate::scene::modify::remap_copied_reactors(&mut scene.session.document, &members);
                scene.copy_hatch_associations(&members);
                for (root, source, target) in remaps {
                    super::super::command_driver::remap_ext_subtree_reference(
                        &mut scene.session.document,
                        root,
                        source,
                        target,
                    );
                    crate::scene::annotative::transform_annotation_contexts(
                        &mut scene.session.document,
                        target,
                        &local,
                    );
                }
                use crate::entities::arch::{settle_copies, Copy};
                let sources = app.copied.clipboard.iter().zip(&entity_handles);
                toolset_copies.extend(sources.map(|(entity, member)| Copy::Entity(entity, *member)));
                settle_copies(
                    &mut scene.session.document,
                    &deps.toolset,
                    &toolset_copies,
                    Some(&local),
                    crate::scene::block_authoring::new_guid,
                );
                let changes: Vec<(document::Handle, crate::scene::ChangeKind)> =
                    entity_handles
                        .iter()
                        .copied()
                        .map(|h| (h, crate::scene::ChangeKind::Added))
                        .collect();
                scene.bump_entities_restyled_with_block_deps(
                    &changes,
                    &[br_handle],
                    std::slice::from_ref(&name),
                );
                // Block defined; now place it interactively so the
                // user picks the drop point (insertion uses the
                // clipboard lower-left corner as the block's base). The
                // clipboard wires rubber-band under the cursor.
                app.tabs[i].dirty = true;
                let wires = app.clipboard_wires(i, turn);
                use crate::modules::insert::insert_block::InsertBlockCommand;
                let cmd = InsertBlockCommand::new_for_block(name, wires, base);
                app.command_line.push_info(&cmd.prompt());
                app.tabs[i].active_cmd = Some(Box::new(cmd));
            }
            Err(e) => app
                .command_line
                .push_error(crate::tf!("PASTEBLOCK: {e}").as_ref()),
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PASTEBLOCK"],
    start_pasteblock
));

fn start_block_point_cancelled(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    app.active_modal = Some(crate::app::ModalKind::BlockDefinition);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["BLOCK_POINT_CANCELLED"],
    start_block_point_cancelled
));

fn start_block_objects_gathered(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if let Some(state) = app.block_dialogs.block_definition.as_mut() {
        state.selected_handles = handles;
    }
    app.tabs[i].active_cmd = None;
    app.active_modal = Some(crate::app::ModalKind::BlockDefinition);
    app.refresh_block_definition_preview();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["BLOCK_OBJECTS_GATHERED"],
    start_block_objects_gathered
));

fn start_wblock_point_cancelled(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    app.active_modal = Some(crate::app::ModalKind::WriteBlock);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["WBLOCK_POINT_CANCELLED"],
    start_wblock_point_cancelled
));

fn start_wblock_objects_gathered(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if let Some(state) = app.dialogs.wblock.as_mut() {
        state.selected_handles = handles;
    }
    app.tabs[i].active_cmd = None;
    app.active_modal = Some(crate::app::ModalKind::WriteBlock);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["WBLOCK_OBJECTS_GATHERED"],
    start_wblock_objects_gathered
));

/// INSERT opens the Blocks palette on the drawing's blocks;
/// -INSERT runs on the command line.
fn start_insert_2(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.command_line
        .push_output("*Insert a block from the Blocks palette");
    let task = app.open_blocks_palette(Some(crate::ui::window::block_palette::Tab::Current));
    Some(Task::batch([task, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["INSERT"],
    start_insert_2
));

fn start_insert(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    use crate::modules::insert::insert_block::InsertBlockCommand;
    let blocks = app.tabs[i].scene.custom_block_names();
    let ranked = app.ranked_block_names(&blocks);
    let snapshot = app.block_usage_snapshot();
    // The remembered name belongs to this drawing; offering one it
    // does not define would leave Enter with nothing to answer.
    let remembered = app.tabs[i].insname.clone();
    let default_name = if blocks
        .iter()
        .any(|name| name.eq_ignore_ascii_case(&remembered))
    {
        remembered
    } else {
        String::new()
    };
    let cmd = InsertBlockCommand::classic(
        ranked,
        snapshot,
        app.prefs.cliprompt_lines.clamp(0, 50) as u8,
        app.block_catalog(),
        default_name,
    );
    app.command_line.push_info(&cmd.prompt());
    app.command_line.set_step_options(cmd.options());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-INSERT"],
    start_insert
));

fn start_minsert(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let blocks = app.tabs[i].scene.custom_block_names();
    if blocks.is_empty() {
        app.command_line.push_error(
            crate::t!("No user-defined blocks found in this drawing.").as_ref(),
        );
    } else {
        use crate::modules::insert::minsert::MinsertCommand;
        let ranked = app.ranked_block_names(&blocks);
        let snapshot = app.block_usage_snapshot();
        let cmd = MinsertCommand::new_with_usage(
            ranked,
            snapshot,
            app.prefs.cliprompt_lines.clamp(0, 50) as u8,
        );
        app.command_line.push_info(&cmd.prompt());
        let opts = cmd.options();
        app.command_line.set_step_options(opts.clone());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MINSERT"],
    start_minsert
));

fn start_blockspaletteclose(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.panels_shown.show_block_palette = false;
    app.block_dialogs.block_palette.placing = None;
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BLOCKSPALETTECLOSE"],
    start_blockspaletteclose
));

fn start_pdfimport(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::CadCommand;
    use crate::modules::insert::pdf_import::PdfImportCommand;
    let command = if cmd == "-PDFIMPORT" {
        PdfImportCommand::command_line()
    } else {
        PdfImportCommand::new()
    };
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PDFIMPORT", "-PDFIMPORT"],
    start_pdfimport
));

fn start_pointcloudcrop(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::CadCommand;
    use crate::modules::insert::pc_crop::PointCloudCropCommand;
    let command = if cmd == "POINTCLOUDUNCROP" {
        PointCloudCropCommand::uncrop()
    } else {
        PointCloudCropCommand::new()
    };
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POINTCLOUDCROP", "POINTCLOUDUNCROP"],
    start_pointcloudcrop
));

/// XCLIP takes block references chosen beforehand; others are
/// left out.
fn start_xclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    use crate::modules::insert::xclip::XclipCommand;
    let inserts: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(_, e)| matches!(e, document::EntityType::Insert(_)))
        .map(|(h, _)| *h)
        .collect();
    let command = if inserts.is_empty() {
        XclipCommand::new()
    } else {
        let clipped = inserts.iter().any(|h| {
            crate::scene::pick::xclip::filter_handle(&app.tabs[i].scene.session.document, *h)
                .is_some()
        });
        XclipCommand::for_inserts(inserts, clipped)
    };
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XCLIP"],
    start_xclip
));

fn start_xattach(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    // Launch the file picker; XAttachPickResult will start the command.
    Some(Task::done(Message::AttachFile(AttachFileMsg::XAttachPick)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XATTACH"],
    start_xattach
));

fn start_wblock(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.lifecycle.read_only {
        app.command_line.push_error(
            crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
        );
        return Some(Task::none());
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    let existing_blocks = app.tabs[i].scene.custom_block_names();
    let default_unit = app.tabs[i].scene.session.document.header.insertion_units;
    let precision = app.tabs[i].scene.session.document.header.linear_unit_precision;
    // "new block" in the drawing's folder, or in Documents for an
    // unsaved drawing; the file type is added when it is written.
    let folder = app.tabs[i]
        .current_path
        .as_ref()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .or_else(crate::sys::documents_dir);
    let default_path = match folder {
        Some(folder) => folder.join("new block").to_string_lossy().to_string(),
        None => "new block".to_string(),
    };
    app.dialogs.wblock = Some(crate::ui::window::wblock::WblockState::new(
        existing_blocks,
        handles,
        default_unit,
        default_path,
        precision,
    ));
    app.active_modal = Some(crate::app::ModalKind::WriteBlock);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["WBLOCK", "WB"],
    start_wblock
));

/// EXTERNALREFERENCES opens the docked External References panel
/// (an open one stays open); EXTERNALREFERENCESCLOSE closes it.
/// (XREFMAN was a provisional name and is not kept, not even as an
/// alias.) The XREF command below is untouched.
pub(super) fn start_externalreferences(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.float_on_first_open(crate::ui::dock::PanelId::ExternalReferences);
    app.panels_shown.show_external_references = true;
    // Always open expanded so the panel is immediately usable;
    // dock it on the right if the user closed it from the layout.
    app.dock_open_at_default(crate::ui::dock::PanelId::ExternalReferences);
    app.refresh_xref_manager();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXTERNALREFERENCES"],
    start_externalreferences
));

/// XOPEN — open the source file of the selected external reference in
/// a new tab (reuses the existence-checked OpenRecent path). With
/// nothing selected it asks to pick one under the point.
fn start_xopen(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let base_dir = app.tabs[i]
        .current_path
        .as_deref()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let selected: Vec<(document::Handle, document::EntityType)> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, entity)| (handle, entity.clone()))
        .collect();
    let had_selection = !selected.is_empty();
    if let Some((_, document::EntityType::Insert(insert))) = selected
        .into_iter()
        .find(|(_, e)| matches!(e, document::EntityType::Insert(_)))
    {
        return Some(
            match xref_source_path(
                &app.tabs[i].scene.session.document,
                &insert.block_name,
                &base_dir,
            ) {
                Ok(path) => {
                    app.command_line.push_output(
                        crate::tf!("XOPEN: opening \"{}\".", path.display()).as_ref(),
                    );
                    Task::done(Message::FileOpen(FileOpenMsg::OpenRecent(path)))
                }
                Err(message) => {
                    app.command_line.push_error(&message);
                    app.finish_dispatch(cmd)
                }
            },
        );
    }
    if had_selection {
        app.command_line.push_error(
            crate::t!("XOPEN: select an external reference (xref) to open.").as_ref(),
        );
        return Some(app.finish_dispatch(cmd));
    }
    let references: std::collections::HashSet<document::Handle> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Insert(insert) => app.tabs[i]
                .scene
                .session.document
                .block_records
                .get(&insert.block_name)
                .filter(|record| record.flags.is_xref || record.flags.is_xref_overlay)
                .map(|_| insert.common.handle),
            _ => None,
        })
        .collect();
    use crate::command::CadCommand;
    let command = crate::modules::insert::xref_cmd::XOpenPickCommand::new(references);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XOPEN"],
    start_xopen
));

fn start_ncopy(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command = crate::modules::draw::modify::ncopy::NcopyCommand::new(
        &app.tabs[i].scene.session.document,
        app.prefs.ncopy_bind,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["NCOPY", "NCOPYALL"],
    start_ncopy
));

/// ARRAYEDIT Source: edit the objects the array repeats in the
/// Block Editor; every item follows when it is saved.
fn start_arrayedit_source_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handle =
        document::Handle::new(cmd["ARRAYEDIT_SOURCE:".len()..].parse().unwrap_or(0));
    let document = &app.tabs[i].scene.session.document;
    let source = crate::scene::assoc_array::array_of_insert(document, handle).and_then(
        |array| {
            document
                .block_records
                .iter()
                .find(|record| record.handle == array.source_block)
                .map(|record| record.name.clone())
        },
    );
    match source {
        Some(name) => {
            return Some(app.dispatch_command(&format!("BEDIT_OPEN:{name}")))
        }
        None => app.command_line.push_error(
            crate::t!("ARRAYEDIT: the selected object is not an associative array.")
                .as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ARRAYEDIT_SOURCE:",
    start: start_arrayedit_source_args,
});

/// ARRAYEDIT's single-item edits: ARRAYEDIT_ITEM:<array>:<op>[:x,y,z…]
/// with E (erase the item at a point), M (move the item at a
/// point by an offset), R (reset every item) or P<objects> (show the objects
/// at the first point in place of the items at the others).
fn start_arrayedit_item_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::scene::assoc_array::{self, ItemEdit};
    let mut parts = cmd["ARRAYEDIT_ITEM:".len()..].split(':');
    let handle = document::Handle::new(parts.next()?.parse().unwrap_or(0));
    let op = parts.next().unwrap_or("");
    let points: Vec<glam::DVec3> = parts
        .filter_map(|p| {
            let v: Vec<f64> = p.split(',').filter_map(|c| c.parse().ok()).collect();
            (v.len() == 3).then(|| glam::DVec3::new(v[0], v[1], v[2]))
        })
        .collect();
    let Some(array) =
        assoc_array::array_of_insert(&app.tabs[i].scene.session.document, handle)
    else {
        app.command_line.push_error(
            crate::t!("ARRAYEDIT: the selected object is not an associative array.")
                .as_ref(),
        );
        return Some(Task::none());
    };
    let location = points.first().and_then(|p| {
        assoc_array::nearest_item(&app.tabs[i].scene.session.document, &array, *p)
    });
    app.push_undo_snapshot(i, "ARRAYEDIT");
    let scene = &mut app.tabs[i].scene;
    let result = match (op, location, points.get(1)) {
        ("R", _, _) => assoc_array::reset_items(scene, &array),
        ("E", Some(location), _) => {
            assoc_array::edit_item(scene, &array, location, ItemEdit::Erase)
        }
        ("M", Some(location), Some(offset)) => {
            assoc_array::edit_item(scene, &array, location, ItemEdit::Move(*offset))
        }
        (op, ..) if op.starts_with('P') && points.len() > 1 => {
            let objects: Vec<document::Handle> =
                op[1..].split(',').filter_map(|h| h.parse().ok()).map(document::Handle::new).collect();
            let items: Vec<[i32; 3]> = points[1..]
                .iter()
                .filter_map(|p| assoc_array::nearest_item(&scene.session.document, &array, *p))
                .collect();
            assoc_array::replace_items(scene, &array, &objects, points[0], &items)
        }
        _ => Err(crate::t!("ARRAYEDIT: no array item there.").into_owned()),
    };
    match result {
        Ok(()) => app.tabs[i].dirty = true,
        Err(error) => app
            .command_line
            .push_error(crate::tf!("ARRAYEDIT: {error}").as_ref()),
    }
    app.finish_pending_history(i);
    app.refresh_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ARRAYEDIT_ITEM:",
    start: start_arrayedit_item_args,
});

/// ARRAYEDIT's counts and spacings: ARRAYEDIT_VALUES:<array>:<name>=<value>…
fn start_arrayedit_values_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::scene::assoc_array;
    let mut parts = command_text["ARRAYEDIT_VALUES:".len()..].split(':');
    let handle = document::Handle::new(parts.next()?.parse().unwrap_or(0));
    let changes: Vec<(&str, f64)> = parts
        .filter_map(|part| part.split_once('='))
        .filter_map(|(name, value)| Some((name, value.parse().ok()?)))
        .collect();
    let document = &app.tabs[i].scene.session.document;
    let Some(array) = assoc_array::array_of_insert(document, handle) else {
        app.command_line
            .push_error(crate::t!("ARRAYEDIT: the selected object is not an associative array.").as_ref());
        return Some(Task::none());
    };
    let params = assoc_array::value_params(document, &array);
    let counts = ["Items", "Rows", "Levels"].map(|name| {
        let changed = changes.iter().find(|(known, _)| *known == name).map(|(_, value)| *value);
        changed.or_else(|| assoc_array::param_value(params, name)).unwrap_or(1.0).max(1.0) as u64
    });
    if !assoc_array::array_items_within_limit(&counts) {
        app.command_line.push_error(
            crate::tf!("Array size exceeds the limit of {} items.", assoc_array::MAX_ARRAY_ITEMS).as_ref(),
        );
        return Some(Task::none());
    }
    app.push_undo_snapshot(i, "ARRAYEDIT");
    match assoc_array::update(&mut app.tabs[i].scene, &array, &changes) {
        Ok(()) => app.tabs[i].dirty = true,
        Err(error) => app.command_line.push_error(crate::tf!("ARRAYEDIT: {error}").as_ref()),
    }
    app.finish_pending_history(i);
    app.refresh_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ARRAYEDIT_VALUES:",
    start: start_arrayedit_values_args,
});

fn start_block_point_picked_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<f64> = cmd["BLOCK_POINT_PICKED ".len()..]
        .split_whitespace()
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    if parts.len() == 3 {
        if let Some(state) = app.block_dialogs.block_definition.as_mut() {
            state.set_base_point(glam::DVec3::new(parts[0], parts[1], parts[2]));
        }
    }
    app.tabs[i].active_cmd = None;
    app.active_modal = Some(crate::app::ModalKind::BlockDefinition);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BLOCK_POINT_PICKED ",
    start: start_block_point_picked_args,
});

fn start_wblock_point_picked_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<f64> = cmd["WBLOCK_POINT_PICKED ".len()..]
        .split_whitespace()
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    if parts.len() == 3 {
        if let Some(state) = app.dialogs.wblock.as_mut() {
            state.show_base_point(glam::DVec3::new(parts[0], parts[1], parts[2]));
        }
    }
    app.tabs[i].active_cmd = None;
    app.active_modal = Some(crate::app::ModalKind::WriteBlock);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WBLOCK_POINT_PICKED ",
    start: start_wblock_point_picked_args,
});

/// A drawing named at -INSERT's block prompt: brought in as a
/// block, then placed.
fn start_insertfile_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::CadCommand;
    use crate::modules::insert::insert_block::InsertBlockCommand;
    let path =
        std::path::PathBuf::from(cmd["_-INSERTFILE ".len()..].trim().trim_matches('"'));
    match app.import_file_as_block(path) {
        Ok(name) => {
            let units = app
                .block_catalog()
                .units
                .remove(&name.to_ascii_uppercase())
                .unwrap_or_default();
            let preview = app.tabs[i].scene.block_preview_wires(&name);
            let mut cmd =
                InsertBlockCommand::classic_for_block(name.clone(), preview, units);
            if let Some(record) = app.tabs[i].scene.session.document.block_records.get(&name) {
                let doc = &app.tabs[i].scene.session.document;
                cmd.set_insertion_points(
                    crate::scene::render_graph::block_base_point(doc, &name),
                    crate::scene::block_grips::insertion_points(doc, record.handle),
                );
            }
            app.command_line.push_info(&cmd.prompt());
            app.tabs[i].active_cmd = Some(Box::new(cmd));
        }
        Err(e) => app.command_line.push_error(e.as_str()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_-INSERTFILE ",
    start: start_insertfile_args,
});

/// ATTSYNC <block>: the named block, without prompts.
fn start_attsync_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let arg = cmd.trim_start_matches("ATTSYNC").trim().to_string();
    let document = &app.tabs[i].scene.session.document;
    let table = crate::modules::insert::block_cmdline::BlockTable::of(document);
    // `*`, `?` and commas name several blocks; `ATTSYNC *` syncs them all.
    let blocks: Vec<String> = table
        .attributed
        .into_iter()
        .filter(|b| {
            arg.split(',')
                .any(|p| crate::io::xref_model::wildcard_match(b, p.trim()))
        })
        .collect();
    if blocks.is_empty() {
        app.command_line.push_output(&format!(
            "Block table contains no attributed block named {arg}."
        ));
    } else {
        app.attsync_blocks(i, &blocks);
        app.command_line.push_output("ATTSYNC complete.");
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ATTSYNC ",
    start: start_attsync_args,
});

/// A block picked in the ribbon gallery.
fn start_blockinsert_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let name = cmd["_BLOCKINSERT ".len()..].trim().to_string();
    Some(
        app.palette_insert(
            crate::ui::window::block_palette::Item::Current(name),
            None,
        ),
    )
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_BLOCKINSERT ",
    start: start_blockinsert_args,
});

fn start_blockspalette_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::ui::window::block_palette::Tab;
    let tab = match cmd["_BLOCKSPALETTE ".len()..].trim() {
        "RECENT" => Tab::Recent,
        "FAVORITES" => Tab::Favorites,
        "LIBRARIES" => Tab::Libraries,
        _ => Tab::Current,
    };
    let task = app.open_blocks_palette(Some(tab));
    Some(Task::batch([task, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_BLOCKSPALETTE ",
    start: start_blockspalette_args,
});

/// A file named after it skips the picker.
fn start_pdfimportfile_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = cmd["_PDFIMPORTFILE ".len()..]
        .trim()
        .trim_matches('"')
        .to_string();
    if crate::scene::model::pdf_raster::registered_source_bytes(&path).is_some()
        || std::path::Path::new(&path).is_file()
    {
        return Some(app.open_pdf_import_file(&path));
    }
    app.command_line.push_error(&format!("{path} not found."));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_PDFIMPORTFILE ",
    start: start_pdfimportfile_args,
});

fn start_xopen_pick_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let value = cmd.trim_start_matches("XOPEN_PICK:").trim();
    let handle = document::Handle::new(
        value
            .parse::<u64>()
            .or_else(|_| u64::from_str_radix(value, 16))
            .unwrap_or(0),
    );
    let base_dir = app.tabs[i]
        .current_path
        .as_deref()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let insert = match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(document::EntityType::Insert(insert)) => insert,
        _ => {
            app.command_line
                .push_error(crate::t!("XOPEN: the reference is gone.").as_ref());
            return Some(app.finish_dispatch(cmd));
        }
    };
    Some(
        match xref_source_path(
            &app.tabs[i].scene.session.document,
            &insert.block_name,
            &base_dir,
        ) {
            Ok(path) => {
                app.command_line.push_output(
                    crate::tf!("XOPEN: opening \"{}\".", path.display()).as_ref(),
                );
                Task::done(Message::FileOpen(FileOpenMsg::OpenRecent(path)))
            }
            Err(message) => {
                app.command_line.push_error(&message);
                app.finish_dispatch(cmd)
            }
        },
    )
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "XOPEN_PICK:",
    start: start_xopen_pick_args,
});

/// ── BASE — drawing insertion base point ───────────────────────
/// Bare BASE picks a point interactively; BASE <x> <y> [z] sets it
/// directly. The base point is stored per active space (model/paper).
fn start_base_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.strip_prefix("BASE").unwrap_or("").trim();
    if rest.is_empty() {
        use crate::modules::insert::base_point::BaseCommand;
        let c = BaseCommand::new(app.current_insertion_base(i));
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    } else {
        let nums: Vec<f64> = rest
            .split([' ', ','])
            .filter(|s| !s.is_empty())
            .filter_map(crate::entities::common::parse_length)
            .collect();
        if nums.len() >= 2 {
            let z = nums.get(2).copied().unwrap_or(0.0);
            let pt = document::types::Vector3::new(nums[0], nums[1], z);
            let is_paper = app.tabs[i].scene.session.current_layout != "Model";
            app.push_undo_snapshot(i, "BASE");
            if is_paper {
                app.tabs[i]
                    .scene
                    .session.document
                    .header
                    .paper_space_insertion_base = pt;
                app.tabs[i].scene.session.persist_current_layout_state();
            } else {
                app.tabs[i]
                    .scene
                    .session.document
                    .header
                    .model_space_insertion_base = pt;
            }
            app.tabs[i].dirty = true;
            if z != 0.0 {
                app.command_line
                    .push_output("Beware, Z insertion base is not zero.");
            }
        } else {
            app.command_line
                .push_error(crate::t!("Usage: BASE <x> <y> [z]").as_ref());
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BASE"],
    start_base_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BASE ",
    start: start_base_args,
});

/// Internal: the base point picked by COPYBASE or CUTBASE — perform
/// the copy, or the cut.
fn start_copybase_at_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let cut = cmd.starts_with("CUTBASE_AT ");
    let coords: Vec<f64> = cmd
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    let handles = app.clipboard_selection(i, cut);
    if cut && coords.len() == 3 && handles.is_empty() {
        // CUTBASE with nothing selected: select the objects, then
        // come back here with the same base point.
        use crate::modules::draw::select::SelectObjectsCommand;
        let select = SelectObjectsCommand::routed("CUTBASE", cmd);
        app.command_line.push_info(&select.prompt());
        app.tabs[i].active_cmd = Some(Box::new(select));
    } else if coords.len() == 3 && !handles.is_empty() {
        let base = glam::DVec3::new(coords[0], coords[1], coords[2]);
        if cut {
            let (count, svg) =
                app.cut_entities_to_clipboard(i, &handles, base, "CUTBASE");
            app.command_line.push_info(
                crate::tf!(
                    "{} object(s) cut to clipboard (base {:.3},{:.3}).",
                    count,
                    base.x,
                    base.y
                )
                .as_ref(),
            );
            return Some(svg);
        }
        let count = app.copy_entities_to_clipboard(i, &handles, base);
        app.command_line.push_info(
            crate::tf!(
                "{} object(s) copied to clipboard (base {:.3},{:.3}).",
                count,
                base.x,
                base.y
            )
            .as_ref(),
        );
        return Some(app.copy_svg_to_system_clipboard(i, &handles));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "COPYBASE_AT ",
    start: start_copybase_at_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CUTBASE_AT ",
    start: start_copybase_at_args,
});

fn start_block(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    let existing_names = app.tabs[i].scene.custom_block_names();
    let default_unit = app.tabs[i].scene.session.document.header.insertion_units;
    let precision = app.tabs[i].scene.session.document.header.linear_unit_precision;
    app.block_dialogs.block_definition = Some(
        crate::ui::window::block_definition::BlockDefinitionState::new(
            existing_names,
            handles,
            default_unit,
            precision,
        ),
    );
    app.active_modal = Some(crate::app::ModalKind::BlockDefinition);
    app.refresh_block_definition_preview();
    // The Name field takes the keyboard when the dialog opens (232).
    Some(crate::ui::window::block_definition::focus_name())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BLOCK", "BMAKE"],
    start_block
));

fn start_pdfimportfile(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Pdf(PdfMsg::ImportPick)))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PDFIMPORTFILE"],
    start_pdfimportfile
));

fn start_clip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let command = crate::modules::insert::xclip::ClipCommand::new();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CLIP"],
    start_clip
));

fn start_xreload(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.check_servers_again(i);
    app.reload_file_refs(i);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(task) = app.start_ifc_reload(None, Vec::new()) {
        return Some(Task::batch([task, app.finish_dispatch(command_text)]));
    }
    // Reload all xrefs for the current drawing. Every direct key
    // leaves the session-unloaded set (reloaded content is live
    // again) with fresh stat baselines on the next refresh. Web:
    // xrefs re-read from the in-session bytes registry, so an
    // unsaved drawing reloads too; native needs the drawing's own
    // folder, but only for relative xref paths.
    #[cfg(target_arch = "wasm32")]
    let base_dir: Option<std::path::PathBuf> = Some(std::path::PathBuf::new());
    #[cfg(not(target_arch = "wasm32"))]
    let base_dir: Option<std::path::PathBuf> = app.reference_dir(i, |_| true);
    if let Some(base_dir) = base_dir {
        {
            let base_dir: &std::path::Path = &base_dir;
            let reload_keys: Vec<u64> = crate::io::xref::collect_entries_with_prev(
                &app.tabs[i].scene.session.document,
                base_dir,
                app.tabs[i].xref_unloaded.as_set(),
                &app.tabs[i].xref_stat_cache.0,
            )
            .iter()
            .map(|e| e.key)
            .collect();
            #[cfg(not(target_arch = "wasm32"))]
            let unchanged = {
                let tab = &app.tabs[i];
                let mut unchanged = tab.ifc_reload_cache.unchanged(&tab.scene.session.document, base_dir);
                unchanged.retain(|key| !tab.xref_unloaded.contains(&key.value()));
                unchanged
            };
            #[cfg(target_arch = "wasm32")]
            let unchanged = std::collections::HashSet::<document::Handle>::new();
            if !unchanged.is_empty() {
                let names: Vec<_> = app.tabs[i].scene.session.document.block_records.iter()
                    .filter(|block| unchanged.contains(&block.handle))
                    .map(|block| block.name.clone())
                    .collect();
                for name in names {
                    app.command_line.push_info(&crate::tr!("ifc-xref", "source-unchanged", name = name));
                }
            }
            let pending: rustc_hash::FxHashSet<_> = app.tabs[i].scene.session.document.block_records
                .iter()
                .filter(|block| (block.flags.is_xref || block.flags.is_xref_overlay)
                    && !block.xref_path.is_empty() && !unchanged.contains(&block.handle))
                .map(|block| block.handle)
                .collect();
            let (infos, upgrades) = if unchanged.is_empty() {
                app.push_undo_snapshot(i, "XREF-RELOAD");
                crate::io::xref::resolve_xrefs_with_ifc_upgrades(
                    &mut app.tabs[i].scene.session.document, base_dir,
                )
            } else if pending.is_empty() {
                (Vec::new(), Vec::new())
            } else {
                app.push_undo_snapshot(i, "XREF-RELOAD");
                crate::io::xref::resolve_xrefs_for_keys_with_ifc_upgrades(
                    &mut app.tabs[i].scene.session.document, base_dir, &pending, None,
                )
            };
            let reload_keys: Vec<_> = reload_keys.into_iter()
                .filter(|key| !unchanged.contains(&document::Handle::new(*key))).collect();
            app.finish_xref_reload_flags(i, &reload_keys, &upgrades, &infos);
            let reloaded=infos.iter().any(|info|matches!(info.status,crate::io::xref::XrefStatus::Loaded|crate::io::xref::XrefStatus::Recovered));
            if !reloaded && (unchanged.is_empty() || !pending.is_empty()) {
                app.discard_last_undo_entry(i);
            }
            // `resolve_xrefs` re-merges ALL references — refresh stat
            // baselines for every currently-Loaded entry so no row
            // reports false Stale.
            {
                let fresh = crate::io::xref::collect_entries_with_prev(
                    &app.tabs[i].scene.session.document,
                    base_dir,
                    app.tabs[i].xref_unloaded.as_set(),
                    &app.tabs[i].xref_stat_cache.0,
                );
                for e in &fresh {
                    if e.status == crate::io::xref_model::RefStatus::Loaded {
                        if let Some(m) = e.modified {
                            app.tabs[i].xref_stat_cache.insert(e.key, m);
                        }
                    }
                }
            }
            for info in &infos {
                // Web: unresolved references surface once below,
                // with the drop hint, instead of a filesystem path
                // no browser can open.
                #[cfg(target_arch = "wasm32")]
                if info.status == crate::io::xref::XrefStatus::NotFound {
                    continue;
                }
                app.report_xref_status(info);
            }
            #[cfg(target_arch = "wasm32")]
            app.warn_unresolved_xrefs(&infos);
            if reloaded {app.post_ref_op(i);}
            #[cfg(not(target_arch = "wasm32"))]
            {
                let tab = &mut app.tabs[i];
                tab.ifc_reload_cache.remember(&tab.scene.session.document, &infos);
            }
        }
    } else {
        app.command_line.push_error(
            crate::t!("XREF  Save the drawing first to resolve relative XREF paths.")
                .as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XRELOAD"],
    start_xreload
));

fn start_paste(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.adopt_foreign_dwg_clipboard();
    if app.copied.clipboard.is_empty() {
        // Paste from a menu or the ribbon goes into the picked cells too.
        if app.tabs[i].scene.session.selection_set.table_cells.is_some() {
            return Some(Task::done(Message::Clipboard(
                crate::ui::messages::ClipboardMsg::PasteShortcutResolved(
                    crate::ui::messages::PasteFocus::None,
                ),
            )));
        }
        return Some(app.read_system_clipboard_for_paste());
    } else {
        let turn = app.clipboard_turn(i);
        let wires = app.clipboard_wires(i, turn);
        let base = app.copied.clipboard_base;
        use crate::modules::draw::clipboard::paste::PasteCommand;
        let cmd = PasteCommand::new(wires, base);
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PASTE", "PASTECLIP"],
    start_paste
));

/// Clips an underlay of `kind`.
fn start_underlay_clip(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
    kind: document::entities::UnderlayType,
) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let command = crate::modules::insert::pdf_clip::PdfClipCommand::for_kind(kind);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["PDFCLIP"], |app, cmd, i| {
    start_underlay_clip(app, cmd, i, document::entities::UnderlayType::Pdf)
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["DWFCLIP"], |app, cmd, i| {
    start_underlay_clip(app, cmd, i, document::entities::UnderlayType::Dwf)
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["DGNCLIP"], |app, cmd, i| {
    start_underlay_clip(app, cmd, i, document::entities::UnderlayType::Dgn)
}));

/// ADCENTER / CONTENTBROWSER — browse another drawing's named
/// content and add it to this one.
fn start_adcenter(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_design_center();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ADCENTER", "CONTENTBROWSER"],
    start_adcenter
));

/// BLOCKSPALETTE opens the Blocks palette; BLOCKSPALETTECLOSE
/// closes it. `_BLOCKSPALETTE <tab>` opens it on a tab.
fn start_blockpalette(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let task = app.open_blocks_palette(None);
    Some(Task::batch([task, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BLOCKPALETTE", "BLOCKSPALETTE"],
    start_blockpalette
));

#[cfg(not(target_arch = "wasm32"))]
fn start_docximport(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.pick_docx_import())
}

#[cfg(not(target_arch = "wasm32"))]
inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DOCXIMPORT"],
    start_docximport
));

fn start_externalreferencesclose(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.panels_shown.show_external_references = false;
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXTERNALREFERENCESCLOSE"],
    start_externalreferencesclose
));

fn start_wblock_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.lifecycle.read_only {
        app.command_line.push_error(
            crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
        );
        return Some(Task::none());
    }
    let rest = if let Some(r) = cmd.strip_prefix("-WBLOCK") {
        r.trim()
    } else if let Some(r) = cmd.strip_prefix("-WB") {
        r.trim()
    } else if let Some(r) = cmd.strip_prefix("WBLOCK") {
        r.trim()
    } else if let Some(r) = cmd.strip_prefix("WB") {
        r.trim()
    } else {
        ""
    };
    if rest.is_empty() {
        // No argument: use selected entities (*) if any, else ask.
        let sel: Vec<_> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        if sel.is_empty() {
            app.command_line.push_error(
                crate::t!("WBLOCK  Select entities first, or: WBLOCK <block name>  or  WBLOCK *").as_ref(),
            );
        } else {
            return Some(Task::done(Message::Wblock(WblockMsg::Save("*".to_string()))));
        }
    } else {
        return Some(Task::done(Message::Wblock(WblockMsg::Save(rest.to_string()))));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-WBLOCK ",
    start: start_wblock_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-WB ",
    start: start_wblock_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WBLOCK ",
    start: start_wblock_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WB ",
    start: start_wblock_args,
});

/// XBIND / -XBIND — copy named symbols out of one reference and
/// leave the reference attached. The bound copy uses the same
/// `PLAN$0$WALLS` names a full BIND produces.
/// XBIND                         list the drawing references
/// XBIND <reference>             list its bindable symbols
/// XBIND <reference> <kind> <name> [<name>…] [<kind> <name>…]
fn start_xbind_any_case(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .trim_start_matches('-')
        .split_once(char::is_whitespace)
        .map(|(_, rest)| rest.trim())
        .unwrap_or("");
    let base_dir: std::path::PathBuf = app.tabs[i]
        .current_path
        .as_ref()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let entries = crate::io::xref::collect_entries_with_prev(
        &app.tabs[i].scene.session.document,
        &base_dir,
        app.tabs[i].xref_unloaded.as_set(),
        &app.tabs[i].xref_stat_cache.0,
    );
    let direct: Vec<_> = entries
        .iter()
        .filter(|entry| entry.parent_key.is_none())
        .collect();
    // A name with a space in it, or one that reads like a symbol type, is quoted.
    let mut words = crate::app::command_driver::quoted_words(rest).into_iter();
    let Some(pattern) = words.next().map(crate::app::command_driver::unquote) else {
        list_bindable_references(app, &direct);
        return Some(app.finish_dispatch(cmd));
    };
    let matched: Vec<_> = direct
        .iter()
        .filter(|entry| crate::io::xref_model::wildcard_match(&entry.name, pattern))
        .collect();
    if matched.is_empty() {
        app.command_line.push_error(
            crate::tf!("XBIND: no reference matches '{}'.", pattern).as_ref(),
        );
        return Some(app.finish_dispatch(cmd));
    }
    if matched.len() > 1 {
        let names: Vec<&str> =
            matched.iter().map(|entry| entry.name.as_str()).collect();
        app.command_line.push_error(
            crate::tf!(
                "XBIND: '{}' matches more than one reference ({}).",
                pattern,
                names.join(", ")
            )
            .as_ref(),
        );
        return Some(app.finish_dispatch(cmd));
    }
    let entry = matched[0];
    let mut requests: Vec<(crate::io::xref::XbindKind, String)> = Vec::new();
    let mut kind: Option<crate::io::xref::XbindKind> = None;
    let mut parse_error = None;
    for word in words {
        if let Some(found) = xbind_kind(word) {
            kind = Some(found);
            continue;
        }
        match kind {
            Some(kind) => requests.push((kind, crate::app::command_driver::unquote(word).to_string())),
            None => {
                parse_error = Some(word.to_string());
                break;
            }
        }
    }
    if let Some(word) = parse_error {
        app.command_line.push_error(
            crate::tf!(
                "XBIND: name a symbol type before '{}' (layer, block, ltype, style, dimstyle).",
                word
            )
            .as_ref(),
        );
        return Some(app.finish_dispatch(cmd));
    }
    if requests.is_empty() {
        list_bindable_symbols(app, i, entry, &base_dir);
        return Some(app.finish_dispatch(cmd));
    }
    app.push_undo_snapshot(i, "XBIND");
    match crate::io::xref::xbind_symbols(
        &mut app.tabs[i].scene.session.document,
        entry.key,
        &base_dir,
        &requests,
    ) {
        Ok(outcome) => {
            report_bound_symbols(app, &outcome);
            if !outcome.imported.is_empty() {
                app.tabs[i].dirty = true;
                app.post_ref_op(i);
            }
        }
        Err(error) => app.command_line.push_error(&error),
    }
    Some(app.finish_dispatch(cmd))
}

/// XBIND alone: the drawing references it can bind from.
fn list_bindable_references(
    app: &mut OpenCADStudio,
    direct: &[&crate::io::xref_model::ReferenceEntry],
) {
    if direct.is_empty() {
        app.command_line
            .push_info(crate::t!("No drawing references to bind from.").as_ref());
    } else {
        app.command_line
            .push_output(crate::t!("Bindable references:").as_ref());
        for entry in direct {
            app.command_line
                .push_output(crate::tf!("  {}", entry.name).as_ref());
        }
        app.command_line.push_error(
            crate::t!(
                "Usage: XBIND <reference> <layer|block|ltype|style|dimstyle> <name> …"
            )
            .as_ref(),
        );
    }
}

/// XBIND with a reference alone: the symbols it can bind from it.
fn list_bindable_symbols(
    app: &mut OpenCADStudio,
    i: usize,
    entry: &crate::io::xref_model::ReferenceEntry,
    base_dir: &std::path::Path,
) {
    match crate::io::xref::xbind_list(
        &app.tabs[i].scene.session.document,
        entry.key,
        base_dir,
    ) {
        Ok(symbols) => {
            if symbols.is_empty() {
                app.command_line.push_info(
                    crate::tf!("No bindable symbols in \"{}\".", entry.name)
                        .as_ref(),
                );
            } else {
                app.command_line.push_output(
                    crate::tf!("Bindable symbols in \"{}\":", entry.name).as_ref(),
                );
                for (kind, name) in symbols {
                    app.command_line.push_output(
                        crate::tf!("  {} {}", kind.label(), name).as_ref(),
                    );
                }
            }
        }
        Err(error) => app.command_line.push_error(&error),
    }
}

/// Says what XBIND bound under which name, and what it did not find.
fn report_bound_symbols(app: &mut OpenCADStudio, outcome: &crate::io::xref::XbindOutcome) {
    for (kind, source_name, host_name) in &outcome.imported {
        app.command_line.push_output(
            crate::tf!(
                "XBIND: \"{}\" {} {} -> {}",
                outcome.reference,
                kind.label(),
                source_name,
                host_name
            )
            .as_ref(),
        );
    }
    for (kind, pattern) in &outcome.missing {
        app.command_line.push_error(
            crate::tf!(
                "XBIND: no {} matching '{}' in \"{}\".",
                kind.label(),
                pattern,
                outcome.reference
            )
            .as_ref(),
        );
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.eq_ignore_ascii_case("XBIND") || cmd.to_ascii_uppercase().starts_with("XBIND ") || cmd.eq_ignore_ascii_case("-XBIND") || cmd.to_ascii_uppercase().starts_with("-XBIND "),
    start: start_xbind_any_case,
});

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 210,
    dispatch: |app, cmd, _i| app.dispatch_erstate(cmd),
});

#[cfg(test)]
mod tests;

/// Ctrl+C puts the selection on the system clipboard as SVG for other
/// programs (#2018). They look for it under the `image/svg+xml` format (a
/// registered clipboard format on Windows, a selection target on X11);
/// text alone is pasted as text or not at all.
#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
mod svg_clipboard_format_tests;

inventory::submit!(crate::command::CommandStart::new(
    &["CUTBASE"],
    || Box::new(crate::modules::draw::clipboard::copy_base::CopyBaseCommand::cut())
));

inventory::submit!(crate::command::CommandStart::new(&["IMAGECLIP"], || {
    Box::new(crate::modules::insert::pdf_clip::PdfClipCommand::image())
}));

fn start_ifc_v2_reload(app:&mut OpenCADStudio,command_text:&str,i:usize)->Option<Task<Message>> {
    #[cfg(target_arch="wasm32")]
    let base=Some(std::path::PathBuf::new());
    #[cfg(not(target_arch="wasm32"))]
    let base=app.tabs[i].current_path.as_deref().and_then(std::path::Path::parent).map(std::path::Path::to_path_buf);
    if let Some(base)=base {
        app.push_undo_snapshot(i,"XREF-RELOAD");
        let infos=crate::io::xref::ifc_slice::reload_v2(&mut app.tabs[i].scene.session.document,&base);
        if infos.iter().any(|i|i.status==crate::io::xref::XrefStatus::Loaded) {app.post_ref_op(i);}
        else {app.discard_last_undo_entry(i);}
        for info in &infos {app.report_xref_status(info);}
        if infos.is_empty() {app.command_line.push_output("IFC v2: no untracked v2 references to reload.");}
    } else {app.command_line.push_error(crate::t!("XREF  Save the drawing first to resolve relative XREF paths.").as_ref());}
    Some(app.finish_dispatch(command_text))
}
inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["IFCXREFRELOADV2"],
    start_ifc_v2_reload
));
