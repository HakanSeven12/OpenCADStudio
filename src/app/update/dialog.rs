//! `dialog` arms and helpers, split out of the original `update.rs` (#mechanical decomposition).

#![allow(unused_imports)]
use super::util::*;
use super::format_size;
use crate::app::helpers::{parse_coord, ucs_rotate_vec, ucs_to_wcs, ucs_z_axis, CoordKind};
use crate::app::{Message, OpenCADStudio, POLY_START_DELAY_MS};
use crate::modules::ModuleEvent;
use crate::scene::model::object::GripApply;
use crate::scene::pick::grip::{find_hit_grip, find_hit_grip_paper, find_hit_grip_rte, GripEdit};
use crate::scene::{
    self, hover_id, CubeRegion, Scene, VIEWCUBE_DRAW_PX, VIEWCUBE_PAD, VIEWCUBE_PX,
};
use crate::ui::window::block_palette::BlockPaletteMsg;
use crate::ui::PropertiesPanel;
use document::types::Color as AcadColor;
use document::{EntityType as AcadEntityType, Handle};
use iced::time::Instant;
use iced::{mouse, Point, Task};
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::PluginMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::RenderMenuMsg;

/// A picked row of the reference list: key, name, kind, and whether it is
/// nested in another reference.
type PickedRow = (u64, String, crate::io::xref_model::RefKind, bool);

impl OpenCADStudio {
    pub(in crate::app) fn open_save_dialog_window(&mut self, tab_idx: usize) -> Task<Message> {
        if self.refuse_block_test_save(tab_idx) {
            return Task::none();
        }
        // Every entry here is Save-As semantics (the SAVEAS command, the
        // recovery save-as, the native failure redirects): the user is
        // choosing a destination, so on the web the FS Access picker must
        // open even when the tab already holds a handle (plain Save sets
        // the flag back in save_with_default_format).
        #[cfg(target_arch = "wasm32")]
        {
            self.save_dialog.save_plain_reuse_fs_handle = false;
        }
        // Default the format dropdown to the loaded file's own format — its
        // DWG-vs-DXF kind (from the extension) and its version (from the parsed
        // document) — so Save-As round-trips the format instead of silently
        // re-targeting it. A new/unsaved drawing has no source format, so it
        // uses the application-wide default chosen in Options (#529).
        self.save_dialog.save_dialog_format = if self.tabs[tab_idx].current_path.is_some() {
            self.source_save_format(tab_idx)
        } else {
            self.new_drawing_format().0.to_string()
        };

        self.save_dialog.ifccad_storage = self.tabs[tab_idx]
            .ifccad_session.as_ref().and_then(ocs_save::IfccadSession::storage)
            .unwrap_or(ocs_save::NEW_IFCCAD_STORAGE);
        // Keep legacy .cbor files readable and save them in place on QSAVE.
        // Save As presents one IFCCAD entry for both encodings.
        if self.save_dialog.save_dialog_format == "IFCCAD CBOR" {
            self.save_dialog.save_dialog_format = "IFCCAD".into();
        }
        // Pre-fill the default file name from the current path or the tab name;
        // the destination folder comes from the native OS dialog that follows.
        if let Some(p) = &self.tabs[tab_idx].current_path.clone() {
            if let Some(name) = p.file_name() {
                self.save_dialog.save_dialog_filename = name.to_string_lossy().into_owned();
            }
        } else {
            let (ext, _) = crate::io::parse_save_format(&self.save_dialog.save_dialog_format);
            self.save_dialog.save_dialog_filename = format!("{}.{ext}", self.tabs[tab_idx].tab_display_name());
        }
        if self.tabs[tab_idx].recovery_save_as_required {
            let (ext, _) = crate::io::parse_save_format(&self.save_dialog.save_dialog_format);
            let stem = std::path::Path::new(&self.save_dialog.save_dialog_filename)
                .file_stem()
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_else(|| self.tabs[tab_idx].tab_display_name());
            self.save_dialog.save_dialog_filename = format!("{stem}_recovered.{ext}");
        }
        self.save_warnings.aec_drop_acknowledged = false;
        if self.save_dialog.save_dialog_format == "IFCCAD" {
            let path = std::path::Path::new(&self.save_dialog.save_dialog_filename);
            self.save_dialog.save_dialog_filename = path.with_extension("ifccad").to_string_lossy().into_owned();
        }
        self.active_modal = Some(crate::app::ModalKind::SaveDialog);
        self.save_dialog.cad_version = "2018".into();
        self.refresh_save_preview(tab_idx)
    }

    pub(in crate::app) fn close_save_dialog_window(&mut self) -> Task<Message> {
        self.save_dialog.preview.pending = false;
        self.save_warnings.aec_drop_acknowledged = false;
        if self.focus_dialog(crate::app::ModalKind::SaveDialog) {
            self.active_modal = None;
            self.reset_modal_geometry();
        }
        Task::none()
    }

    pub(in crate::app) fn open_unsaved_dialog_window(&mut self) -> Task<Message> {
        // The list comes back while Apply runs when Save As is cancelled:
        // pause Apply without marking the drawing as failed (real save errors
        // mark `failed` in `restore_failed_save_continuation`).
        if self.pending.quit_list.applying {
            self.pending.quit_list.applying = false;
            self.pending.quit_list.current = None;
        }
        self.active_modal = Some(crate::app::ModalKind::Unsaved);
        // Native prompts open in their own window after measurement. A main
        // window gain_focus task can run after that window opens and steal its
        // keyboard, including when two tabs are closed independently. Let the
        // new window take focus on opening; only raise an existing prompt.
        #[cfg(not(target_arch = "wasm32"))]
        let target = self.tool_ui.tool_windows.iter()
            .find(|tool| tool.kind == crate::app::ModalKind::Unsaved)
            .and_then(|tool| tool.window)
            .or_else(|| self.windows.main_window.filter(|_| {
                self.tool_ui.tool_windows.iter().any(|tool| {
                    tool.kind == crate::app::ModalKind::Unsaved && tool.in_canvas()
                })
            }));
        #[cfg(target_arch = "wasm32")]
        let target = self.windows.main_window;
        // Keep the urgency hint for backgrounded applications even before
        // the new prompt has its own window.
        let focus = Task::batch([
            target.map(iced::window::gain_focus).unwrap_or_else(Task::none),
            target.or(self.windows.main_window).map(|id| {
                iced::window::request_user_attention(id, Some(iced::window::UserAttention::Critical))
            }).unwrap_or_else(Task::none),
        ]);
        // A previously focused command input must not capture the answer.
        Task::batch([focus, self.unfocus_widgets()])
    }

    pub(in crate::app) fn close_unsaved_dialog_window(&mut self) -> Task<Message> {
        if self.focus_dialog(crate::app::ModalKind::Unsaved) {
            self.active_modal = None;
            self.reset_modal_geometry();
        }
        Task::none()
    }

    /// Close the palette a ribbon button opens when it shows already: the
    /// button shows and hides it, while its command, typed, only opens it.
    /// `None` for any other button, or when the palette does not show.
    fn close_shown_palette(&mut self, command: &str) -> Option<Task<Message>> {
        use crate::ui::dock::{DockMsg, PanelId};
        let line = crate::ui::cui::xml::plain_line(command).to_ascii_uppercase();
        let panel = match line.as_str() {
            "TOOLPALETTES" => PanelId::ToolPalettes,
            "BLOCKPALETTE" | "BLOCKSPALETTE" => PanelId::BlockPalette,
            "ADCENTER" => PanelId::DesignCenter,
            "EXTERNALREFERENCES" => PanelId::ExternalReferences,
            "GEOMETRYCLEANUPOPEN" => PanelId::GeometryCleanup,
            // Let the command reveal a collapsed manager on the first click (#6238).
            "LAYERS" if self.dock_panel_on_screen(PanelId::Layers) => PanelId::Layers,
            _ => return None,
        };
        if !self.dock_panel_visible(panel) {
            return None;
        }
        Some(match panel {
            PanelId::ToolPalettes => self.set_tool_palettes_open(false),
            PanelId::GeometryCleanup => {
                self.set_geometry_cleanup(false);
                Task::none()
            }
            _ => self.on_dock(DockMsg::Close(panel)),
        })
    }

    pub(super) fn on_ribbon_tool_click(
        &mut self,
        tool_id: String,
        event: ModuleEvent,
    ) -> Task<Message> {
        // Commands use `start_allowed`; other events need a drawing
        // and stay blocked on the Start page (#299, #388, #389).
        if self.tabs[self.active_tab].is_start && !matches!(event, ModuleEvent::Command(_)) {
            self.ribbon.close_dropdown();
            self.command_line
                .push_info(crate::t!("No drawing open — use New or Open first.").as_ref());
            return Task::none();
        }
        // Dismiss any open dropdown / collapsed-panel flyout on tool use.
        self.ribbon.close_dropdown();
        if let ModuleEvent::Command(cmd) = &event {
            if let Some(task) = self.close_shown_palette(cmd) {
                return task;
            }
        }
        // An object snap button leaves the running command's tool lit, as
        // the Hatch and Text Editor tabs' tools do: those show the settings
        // of the hatch or the text.
        if !matches!(&event, ModuleEvent::Command(cmd) if crate::app::commands::is_point_modifier_token(cmd)
            || crate::app::commands::is_context_tool(cmd))
        {
            self.ribbon.activate_tool(&tool_id);
        }
        match event {
            // `dispatch_command` turns a one-shot tool's highlight off
            // again once nothing is left running (#355).
            ModuleEvent::Command(cmd) => {
                // A button of the user's runs its macro as a menu item does
                // (the ribbon's own `_` commands run as they are).
                if crate::ui::cui::xml::runs_as_macro(&cmd) || cmd.contains(';') {
                    return self.update(Message::MenuCommand(cmd));
                }
                return self.dispatch_ribbon_command(&cmd);
            }
            ModuleEvent::OpenFileDialog => {
                self.command_line
                    .push_info(crate::t!("Open DWG/DXF: not yet implemented.").as_ref());
            }
            ModuleEvent::ClearModels => {
                let i = self.active_tab;
                self.tabs[i].scene.clear();
                self.tabs[i].note_drawing_cleared();
                *self.tabs[i].properties = PropertiesPanel::empty();
                self.command_line
                    .push_output(crate::t!("Scene cleared.").as_ref());
            }
            ModuleEvent::SetVisualStyle(name) => {
                use crate::modules::view::visual_style;
                match visual_style::mode_for_keyword(&name) {
                    Some(mode) => return Task::done(Message::RenderMenu(RenderMenuMsg::SetRenderMode(mode))),
                    None => {
                        // Name the styles that do exist, from the same
                        // list every other caller reads.
                        self.command_line
                            .push_error(crate::tf!("Unknown visual style \"{name}\".").as_ref());
                        self.command_line
                            .push_info(crate::t!(visual_style::keyword_prompt()).as_ref());
                    }
                }
            }
            ModuleEvent::ToggleLayers => {
                return Task::done(Message::Panels(PanelsMsg::ToggleLayers));
            }
            ModuleEvent::PluginFileDialog {
                command,
                title,
                filter_name,
                extensions,
            } => {
                return Task::perform(
                    async move {
                        let exts: Vec<&str> = extensions.iter().map(|s| s.as_str()).collect();
                        let path = crate::sys::file_dialog()
                            .set_title(title)
                            .add_filter(filter_name, &exts)
                            .add_filter(crate::t!("All Files").as_ref(), &["*"])
                            .pick_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h));
                        (command, path)
                    },
                    |(command, path)| Message::Plugin(PluginMsg::FileDialogResult { command, path }),
                );
            }
            // A browser picks files, not folders.
            #[cfg(target_arch = "wasm32")]
            ModuleEvent::PluginFolderDialog { .. } => {}
            #[cfg(not(target_arch = "wasm32"))]
            ModuleEvent::PluginFolderDialog { command, title } => {
                return Task::perform(
                    async move {
                        let path = crate::sys::file_dialog()
                            .set_title(title)
                            .pick_folder()
                            .await
                            .map(|h| crate::sys::handle_path(&h));
                        (command, path)
                    },
                    |(command, path)| Message::Plugin(PluginMsg::FileDialogResult { command, path }),
                );
            }
        }
        // Every non-Command event above is a one-shot (state toggle,
        // clear, dialog spawn) — nothing stays running to clear the
        // highlight later, so turn it off here. (#355)
        self.ribbon.deactivate_tool();
        Task::none()
    }

    pub(super) fn on_unsaved_dialog_discard(&mut self) -> Task<Message> {
        match self.pending.pending_close.take() {
            Some(crate::app::PendingClose::Tab(tab_id)) => {
                let close_win = self.close_unsaved_dialog_window();
                // Resolve the id now: the tab may have closed while
                // the dialog was open (batched close, automation),
                // in which case there is nothing left to discard.
                let Some(idx) = self.tabs.iter().position(|t| t.id == tab_id) else {
                    return Task::batch([close_win, self.continue_tab_close_queue()]);
                };
                self.close_tab_at(idx, None, true);
                return Task::batch([close_win, self.continue_tab_close_queue()]);
            }
            Some(crate::app::PendingClose::Quit) => {
                if let Some(idx) = self.next_unsaved_at_quit() {
                    self.tabs[idx].dirty = false;
                }
                if self.next_unsaved_at_quit().is_some() {
                    // Another edited drawing: ask about it, in front.
                    self.pending.pending_close = Some(crate::app::PendingClose::Quit);
                    return self.open_unsaved_dialog_window();
                } else {
                    let close_win = self.close_unsaved_dialog_window();
                    return Task::batch(vec![close_win, self.exit_app()]);
                }
            }
            None => {}
        }
        Task::none()
    }

    pub(super) fn on_unsaved_dialog_save(&mut self) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(pending) = self.pending.pending_close.clone() else {
                return Task::none();
            };
            let (idx, continuation) = match pending {
                crate::app::PendingClose::Tab(tab_id) => {
                    // The pending target is an id; resolve it against the
                    // current tab list so a tab closed in the meantime can
                    // neither panic the save path nor save the wrong file.
                    let Some(idx) = self.tabs.iter().position(|t| t.id == tab_id) else {
                        self.pending.pending_close = None;
                        return Task::batch([
                            self.close_unsaved_dialog_window(),
                            self.continue_tab_close_queue(),
                        ]);
                    };
                    (idx, crate::app::SaveContinuation::CloseTab)
                }
                crate::app::PendingClose::Quit => {
                    let Some(idx) = self.next_unsaved_at_quit() else {
                        self.pending.pending_close = None;
                        return Task::batch([self.close_unsaved_dialog_window(), self.exit_app()]);
                    };
                    (idx, crate::app::SaveContinuation::Quit)
                }
            };

            let tab_id = self.tabs[idx].id;
            if self.file_jobs.active_save_jobs.contains_key(&tab_id) && !self.autosave_is_running(tab_id) {
                self.command_line
                    .push_info(crate::t!("Save already running for this drawing.").as_ref());
                return Task::none();
            }

            if !self.tabs[idx].recovery_save_as_required {
                if let Some(path) = self.tabs[idx].current_path.clone() {
                    let version = self.tabs[idx].scene.session.document.version;
                    self.prepare_native_save(idx);
                    let close = self.close_unsaved_dialog_window();
                    let save = self.queue_native_save(
                        idx,
                        crate::app::NativeSave {
                            path,
                            version,
                            purpose: crate::app::SavePurpose::Manual,
                            continuation,
                            set_current_path: false,
                            check_external_change: true,
                        },
                    );
                    return Task::batch([close, save]);
                }
            }

            self.active_tab = idx;
            self.save_dialog.save_dialog_for_unsaved = true;
            let close = self.close_unsaved_dialog_window();
            let save = self.save_with_default_format(idx);
            Task::batch([close, save])
        }

        #[cfg(target_arch = "wasm32")]
        {
            // Same guard the native half runs against active_save_jobs
            // above: while a web save is between capture and completion,
            // refuse a second one (the window is seconds — refuse, don't
            // queue) instead of letting two serializer rounds race for the
            // same tab's bookkeeping.
            if let Some(busy_tab) = crate::io::fs_access::web_save_in_flight() {
                if self.tabs.iter().any(|tab| tab.id == busy_tab) {
                    self.command_line
                        .push_info(crate::t!("Save already running for this drawing.").as_ref());
                    return Task::none();
                }
                // Stale marker (its tab closed before settling): clear it
                // rather than block this save forever.
                crate::io::fs_access::end_web_save(busy_tab);
            }
            match self.pending.pending_close.take() {
                Some(crate::app::PendingClose::Tab(tab_id)) => {
                    let Some(idx) = self.tabs.iter().position(|t| t.id == tab_id) else {
                        return Task::batch([
                            self.close_unsaved_dialog_window(),
                            self.continue_tab_close_queue(),
                        ]);
                    };
                    self.pending.pending_close = Some(crate::app::PendingClose::Tab(tab_id));
                    self.save_dialog.save_dialog_for_unsaved = true;
                    let close = self.close_unsaved_dialog_window();
                    let save = self.save_with_default_format(idx);
                    Task::batch([close, save])
                }
                Some(crate::app::PendingClose::Quit) => {
                    if let Some(idx) = self.next_unsaved_at_quit() {
                        self.active_tab = idx;
                        self.pending.pending_close = Some(crate::app::PendingClose::Quit);
                        self.save_dialog.save_dialog_for_unsaved = true;
                        let close = self.close_unsaved_dialog_window();
                        let save = self.save_with_default_format(idx);
                        Task::batch([close, save])
                    } else {
                        Task::batch([self.close_unsaved_dialog_window(), self.exit_app()])
                    }
                }
                None => Task::none(),
            }
        }
    }

    /// Build a unique block name from a file stem: the stem itself, then
    /// "stem (2)", "stem (3)", … on collisions.
    fn block_name_from_file(&self, stem: &str) -> String {
        let i = self.active_tab;
        let base = stem.trim();
        if base.is_empty() {
            return self.unique_block_name("Block");
        }
        let doc = &self.tabs[i].scene.session.document;
        if doc.block_records.get(base).is_none() {
            return base.to_string();
        }
        let mut n = 2;
        loop {
            let name = format!("{base} ({n})");
            if doc.block_records.get(&name).is_none() {
                return name;
            }
            n += 1;
        }
    }

    /// Load an external DWG/DXF at `path` and define its model-space contents as
    /// one new block in the active drawing. Returns the new block's name, or an
    /// error message. Nested block definitions are imported first so nested
    /// INSERTs render (AutoCAD's "inserting a drawing imports its block defs").
    pub(in crate::app) fn import_file_as_block(
        &mut self,
        path: std::path::PathBuf,
    ) -> Result<String, String> {
        self.import_drawing_block(path, false)
    }

    /// [`Self::import_file_as_block`]; with `redefine` a block already named
    /// after the file takes the file's contents instead of a new name.
    pub(super) fn import_drawing_block(
        &mut self,
        path: std::path::PathBuf,
        redefine: bool,
    ) -> Result<String, String> {
        let doc = crate::io::load_file(&path).map_err(|e| e.to_string())?;
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Block".to_string());
        self.import_document_block(doc, stem, redefine)
    }

    /// Define one block in the active drawing from a loaded `Document`'s
    /// model-space entities (base = the file's model-space insertion base).
    #[cfg(test)]
    fn import_document_as_block(
        &mut self,
        doc: document::Document,
        stem: String,
    ) -> Result<String, String> {
        self.import_document_block(doc, stem, false)
    }

    /// The definitions just brought in from `source`, as the record there and
    /// the name here, keep the visibility parameters BricsCAD gave them.
    pub(in crate::app) fn adopt_visibility_parameters<'a>(
        &mut self,
        i: usize,
        source: &document::Document,
        blocks: impl Iterator<Item = (Handle, &'a str)>,
    ) {
        let scene = &mut self.tabs[i].scene;
        let records = &scene.session.document.block_records;
        let blocks: Vec<_> = blocks
            .filter_map(|(from, name)| Some((from, records.get(name)?.handle)))
            .collect();
        if let Err(error) = scene.adopt_bricscad_blocks(source, &blocks) {
            self.command_line.push_error(crate::t!(error).as_ref());
        }
    }

    pub(in crate::app) fn import_document_block(
        &mut self,
        doc: document::Document,
        stem: String,
        redefine: bool,
    ) -> Result<String, String> {
        let i = self.active_tab;
        // Model-space block record handle (Layout object first, name fallback).
        let model_br = Self::model_space_record(&doc);
        // A drawing holding nothing but a reference to a dynamic block, or to
        // the block it is named after, stands for that block: its members come
        // in under the drawing's name, parameters and states included, not a
        // block around it that hides them (#6308).
        let own_block = sole_reference(&doc, model_br, stem.trim());
        let model_br = own_block.as_ref().map_or(model_br, |(record, _)| *record);
        let mut entities = Self::block_members(&doc, model_br);
        if entities.is_empty() {
            return Err("No model-space entities in that file.".to_string());
        }
        let file_units = doc.header.insertion_units;
        let base = match &own_block {
            Some((_, block)) => crate::scene::render_graph::block_base_point(&doc, block),
            None => doc.header.model_space_insertion_base,
        };
        let base = glam::DVec3::new(base.x, base.y, base.z);
        let redefine = redefine
            && self.tabs[i]
                .scene
                .session.document
                .block_records
                .get(stem.trim())
                .is_some();
        let name = if redefine {
            stem.trim().to_string()
        } else {
            self.block_name_from_file(&stem)
        };
        // Capture every table record needed by the top-level entities and their
        // nested block definitions. Importing only the definitions leaves
        // source-only layers, linetypes, and text/dimension styles dangling.
        let mut deps = crate::app::ClipboardDeps::capture_drawing(&doc, &entities);
        let toolset_sources = if deps.toolset.is_empty() { Vec::new() } else { entities.clone() };
        // The entities' extension dictionaries are the file's handles: each
        // captured graph is recreated on the new members below (#4801).
        let top_count = entities.len();
        for entity in &mut entities {
            Self::drop_dictionary_handles(entity);
        }
        // Capture the imported file's nested block definitions once. When a
        // name collides with a block already in the active drawing, we must
        // *preserve both*: keep the destination's block and import the file's
        // under a unique name, then re-point every INSERT at the renamed one —
        // otherwise a nested reference silently resolves to the destination's
        // unrelated definition. (#135-style collision, but for file imports.)
        let mut defs = deps.blocks.clone();
        let rename_map = self.names_for_imported(i, &name, &defs);
        deps.toolset.rename_blocks(|name| rename_map.get(name).cloned());
        Self::rename_nested_blocks(&mut entities, &mut defs, &rename_map);
        // A drawing written out from a dynamic block keeps the block's
        // parameters and actions on its model space; the new definition
        // takes them over, as the file's nested definitions do theirs.
        let base_point = document::types::Vector3::new(base.x, base.y, base.z);
        let file_def = (!redefine)
            .then(|| crate::scene::block_authoring::export_graph(&doc, model_br))
            .flatten()
            .map(|graph| crate::app::BlockDef {
                name: name.clone(),
                base_point,
                entities: entities.clone(),
                source: model_br,
                evaluated_from: None,
                graph: Some(graph),
                // The file's own objects bring theirs below (#4801).
                member_fields: Vec::new(),
            });
        // Every mutation below belongs to the one INSERT FILE undo step.
        self.push_undo_snapshot(i, "INSERT FILE");
        self.merge_dependencies(i, &deps);
        crate::app::command_driver::clipboard::adopt_definitions(
            &mut self.tabs[i].scene.session.document,
            &deps,
            entities.iter_mut().chain(defs.iter_mut().flat_map(|def| def.entities.iter_mut())),
        );
        for def in &defs {
            self.tabs[i]
                .scene
                .define_block_raw(&def.name, def.base_point, def.entities.clone());
        }
        if redefine {
            if let Err(err) = self.tabs[i]
                .scene
                .redefine_block_raw(&name, base_point, entities)
            {
                self.command_line.push_error(&err);
                return Err(err);
            }
        } else if file_def.is_some() {
            Self::define_in_file_coordinates(
                &mut self.tabs[i].scene,
                entities,
                &name,
                base_point,
            )?;
        } else {
            self.tabs[i]
                .scene
                .define_block_from_owned_entities(entities, &name, base)?;
        }
        {
            use crate::app::command_driver::clipboard::{block_record_map, import_block_def_graph};
            let document = &mut self.tabs[i].scene.session.document;
            let records = block_record_map(document, &defs);
            for def in defs.iter().chain(file_def.iter()) {
                import_block_def_graph(document, def, &records);
            }
            // A file does not name its block; the definition made of it does.
            if let Some(record) = file_def
                .as_ref()
                .and_then(|_| document.block_records.get(&name))
                .map(|record| record.handle)
            {
                crate::scene::block_authoring::refresh_copied_identity(document, record, &name);
            }
        }
        if !redefine {
            let named = defs.iter().map(|def| (def.source, def.name.as_str()));
            self.adopt_visibility_parameters(i, &doc, named.chain([(model_br, name.as_str())]));
        }
        // The model-space entities' own graphs come along on fresh handles:
        // a dynamic reference keeps the link to its definition, an
        // annotative object its scale contexts (#4801).
        {
            let document = &mut self.tabs[i].scene.session.document;
            let members = document
                .block_records
                .get(&name)
                .map(|record| crate::scene::block_authoring::members(document, record.handle))
                .unwrap_or_default();
            if members.len() == top_count {
                // The other two ways keep the file's own coordinates.
                let to_block = crate::command::EntityTransform::Translate(-base);
                let shift = (!redefine && file_def.is_none()).then_some(&to_block);
                Self::copy_member_graphs(document, &members, &toolset_sources, &deps, &defs, shift);
            }
        }
        // The block is drawn in the file's units: a reference placed later
        // scales by them against the drawing's INSUNITS, as an XREF of the
        // file does (#3474). A unitless file stays unitless.
        if let Some(record) = self.tabs[i].scene.session.document.block_records.get_mut(&name) {
            record.units = file_units;
        }
        self.tabs[i].scene.populate_meshes_from_document();
        self.tabs[i].dirty = true;
        Ok(name)
    }

    /// Drop the extension dictionary an object and its attributes name: the
    /// handles are those of the file it comes from.
    fn drop_dictionary_handles(entity: &mut document::EntityType) {
        entity.common_mut().xdictionary_handle = None;
        if let document::EntityType::Insert(ins) = entity {
            for att in &mut ins.attributes {
                att.common.xdictionary_handle = None;
            }
        }
    }

    /// The graph of a block is in its file's model-space coordinates: keep the
    /// geometry there and put the insertion base on the block.
    fn define_in_file_coordinates(
        scene: &mut crate::scene::Scene,
        entities: Vec<document::EntityType>,
        name: &str,
        base_point: document::types::Vector3,
    ) -> Result<(), String> {
        // The graph is in the file's model-space coordinates: keep the
        // geometry there and put the insertion base on the block.
        scene.define_block_from_owned_entities(entities, name, glam::DVec3::ZERO)?;
        let block = scene
            .session.document
            .block_records
            .get(name)
            .map(|r| r.block_entity_handle);
        if let Some(document::EntityType::Block(block)) =
            block.and_then(|h| scene.session.document.get_entity_mut(h))
        {
            block.base_point = base_point;
        }
        Ok(())
    }

    /// Give the nested definitions their names in the drawing, and every INSERT
    /// of them with it.
    fn rename_nested_blocks(
        entities: &mut [document::EntityType],
        defs: &mut [crate::app::BlockDef],
        rename_map: &std::collections::HashMap<String, String>,
    ) {
        // Rewrite every INSERT in the model-space entities and in every captured
        // definition, then rename the definitions and define them.
        for entity in entities
            .iter_mut()
            .chain(defs.iter_mut().flat_map(|def| def.entities.iter_mut()))
        {
            if let document::EntityType::Insert(ins) = entity {
                if let Some(new_name) = rename_map.get(&ins.block_name) {
                    ins.block_name = new_name.clone();
                }
            }
        }
        for def in defs {
            if let Some(new_name) = rename_map.get(&def.name) {
                def.name = new_name.clone();
            }
        }
    }

    /// The model-space entities' own graphs come along on fresh handles: a
    /// dynamic reference keeps the link to its definition, an annotative object
    /// its scale contexts (#4801).
    fn copy_member_graphs(
        document: &mut document::Document,
        members: &[Handle],
        toolset_sources: &[document::EntityType],
        deps: &crate::app::ClipboardDeps,
        defs: &[crate::app::BlockDef],
        shift: Option<&crate::command::EntityTransform>,
    ) {
        use crate::app::command_driver::clipboard::{block_record_map, def_copies, recreate_ext_objects};
        use crate::entities::arch::{settle_copies, Copy};
        let mut toolset_copies: Vec<Copy> = toolset_sources
            .iter()
            .zip(members)
            .map(|(entity, member)| Copy::Entity(entity, *member))
            .chain(defs.iter().flat_map(|def| def_copies(document, def)))
            .collect();
        let mut records = block_record_map(document, defs);
        for cap in &deps.ext_objects {
            if let Some(&member) = members.get(cap.entity_index) {
                records.insert(cap.src_entity_handle, member);
            }
        }
        for cap in &deps.ext_objects {
            let Some(&member) = members.get(cap.entity_index) else {
                continue;
            };
            let owner = match cap.attribute_index {
                None => Some(member),
                Some(index) => match document.get_entity(member) {
                    Some(document::EntityType::Insert(ins)) => {
                        ins.attributes.get(index).map(|att| att.common.handle)
                    }
                    _ => None,
                },
            };
            let Some(owner) = owner else {
                continue;
            };
            let Some((root, copies)) = recreate_ext_objects(document, cap, Some(owner), &records)
            else {
                continue;
            };
            toolset_copies.extend(copies);
            match (cap.attribute_index, document.get_entity_mut(member)) {
                (None, Some(entity)) => {
                    entity.common_mut().xdictionary_handle = Some(root);
                    crate::entities::property_sets::paste(document, member, &cap.property_sets);
                }
                (Some(index), Some(document::EntityType::Insert(ins))) => {
                    if let Some(att) = ins.attributes.get_mut(index) {
                        att.common.xdictionary_handle = Some(root);
                    }
                }
                _ => {}
            }
        }
        let new_id = crate::scene::block_authoring::new_guid;
        settle_copies(document, &deps.toolset, &toolset_copies, shift, new_id);
    }

    /// The name each nested definition of an imported file gets in the drawing
    /// for the block `name`: its own, unless the drawing or the file uses it.
    fn names_for_imported(
        &self,
        i: usize,
        name: &str,
        defs: &[crate::app::BlockDef],
    ) -> std::collections::HashMap<String, String> {
        let mut rename_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        // Reserve every destination block name plus every imported dependency
        // name, so importing a source file that itself holds "Door" and
        // "Door (2)" cannot generate a colliding second "Door (2)".
        let mut reserved: rustc_hash::FxHashSet<String> = rustc_hash::FxHashSet::default();
        for existing in self.tabs[i].scene.session.document.block_records.names() {
            reserved.insert(existing.to_string());
        }
        for def in defs {
            reserved.insert(def.name.clone());
        }
        // The new block's own name is taken too: a nested definition of that
        // name would be a block inside itself (#6308).
        reserved.insert(name.to_string());
        for def in defs {
            // Keep the name only if it is truly unused in the active drawing.
            let used_in_dest = def.name.eq_ignore_ascii_case(name)
                || self.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .get(&def.name)
                    .is_some();
            let dest_name = if used_in_dest {
                let mut n = 2;
                loop {
                    // An anonymous block (`*U1`) has a number, no title.
                    let candidate = match def.name.strip_prefix('*') {
                        Some(rest) => format!("*{}{n}", rest.trim_end_matches(|c: char| c.is_ascii_digit())),
                        None => format!("{} ({})", def.name, n),
                    };
                    if reserved.insert(candidate.clone()) {
                        break candidate;
                    }
                    n += 1;
                }
            } else {
                reserved.insert(def.name.clone());
                def.name.clone()
            };
            rename_map.insert(def.name.clone(), dest_name);
        }
        rename_map
    }

    /// The objects of the block that an imported drawing becomes.
    fn block_members(doc: &document::Document, model_br: Handle) -> Vec<document::EntityType> {
        if model_br.is_null() {
            Vec::new()
        } else {
            let br = doc.block_records.iter().find(|br| br.handle == model_br);
            let handles = br.map(|b| b.entity_handles.clone()).unwrap_or_default();
            if !handles.is_empty() {
                // Authoritative ownership list (DWG and well-formed DXF).
                handles
                    .iter()
                    .filter_map(|h| doc.get_entity(*h))
                    .filter(|e| {
                        !matches!(
                            e,
                            document::EntityType::Block(_) | document::EntityType::BlockEnd(_)
                        )
                    })
                    .cloned()
                    .collect()
            } else {
                // Legacy DXF that omits 330 group codes: treat null-owner
                // entities as model-space content (mirrors belongs_to_visible_block).
                doc.entities()
                    .filter(|e| {
                        let o = e.common().owner_handle;
                        o == model_br || o.is_null()
                    })
                    .filter(|e| {
                        !matches!(
                            e,
                            document::EntityType::Block(_) | document::EntityType::BlockEnd(_)
                        )
                    })
                    .cloned()
                    .collect()
            }
        }
    }

    /// Model-space block record handle (Layout object first, name fallback).
    fn model_space_record(doc: &document::Document) -> Handle {
        doc
            .objects
            .values()
            .find_map(|o| {
                if let document::objects::ObjectType::Layout(l) = o {
                    (l.name == "Model" && !l.block_record.is_null()).then_some(l.block_record)
                } else {
                    None
                }
            })
            .or_else(|| doc.block_records.get("*Model_Space").map(|br| br.handle))
            .unwrap_or(document::Handle::NULL)
    }

    /// Decode the Xref Manager preview that `request` asks for on a worker
    /// (`reader`; a test can give one that panics); the panel takes it when
    /// the decode ends.
    pub(crate) fn read_xref_manager_preview_with(
        &self,
        request: crate::ui::window::xref_manager::PreviewRequest,
        reader: crate::ui::window::xref_manager::PreviewReader,
    ) -> Task<Message> {
        let crate::ui::window::xref_manager::PreviewRequest {
            generation,
            key,
            entry,
        } = request;
        crate::app::update::background_task(
            crate::t!("External References"),
            move || reader(&entry),
            move |preview| Message::Xref(XrefMsg::PreviewRead(generation, key, preview)),
        )
    }

    /// Light the references of the palette's selected rows in the drawing:
    /// the inserts of a selected drawing reference and the images of a
    /// selected image. The light goes when the cursor moves over the drawing.
    pub(crate) fn highlight_selected_references(&mut self) {
        use crate::io::xref_model::RefKind;
        let panel = &self.xref_ui.xref_manager;
        let picked: Vec<&crate::io::xref_model::ReferenceEntry> = panel
            .selected
            .iter()
            .filter(|index| !panel.nested.contains(index))
            .filter_map(|index| panel.entries.get(*index))
            .collect();
        let i = self.active_tab;
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|e| match e {
                AcadEntityType::Insert(ins) => picked
                    .iter()
                    .any(|r| r.kind == RefKind::DwgXref && ins.block_name.eq_ignore_ascii_case(&r.name)),
                AcadEntityType::RasterImage(img) => img.definition_handle.is_some_and(|def| {
                    picked.iter().any(|r| r.kind == RefKind::Image && r.key == def.value())
                }),
                _ => false,
            })
            .map(|e| e.common().handle)
            .collect();
        self.tabs[i].scene.set_box_hover_highlights(&handles);
    }

    /// Rebuild the Reference Manager's entry list from the active drawing.
    /// Uses the tab's session sets (unloaded + stat baseline) so CLI and
    /// palette agree; writes fresh load-time mtimes back into the tab's stat
    /// cache (`Stale` detectable from the second refresh on). Records the
    /// tab's `edit_revision` so the palette auto-rescans on doc changes.
    pub(crate) fn refresh_xref_manager(&mut self) {
        let i = self.active_tab;
        let base_dir: std::path::PathBuf = self.tabs[i]
            .current_path
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let tab_id = self.tabs[i].id;
        let revision = self.tabs[i].edit_revision;
        self.xref_ui.xref_manager.set_source_tab(tab_id);
        let (host_name, host_path) = match &self.tabs[i].current_path {
            Some(p) => (
                p.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                p.to_string_lossy().into_owned(),
            ),
            None => (String::new(), String::new()),
        };
        let tab = &mut self.tabs[i];
        let doc = &tab.scene.session.document;
        let mut entries = crate::io::xref::collect_entries_with_prev(
            doc,
            &base_dir,
            tab.xref_unloaded.as_set(),
            &tab.xref_stat_cache.0,
        );
        // Native sources can replace nested rows. Index the final rows so
        // tree actions and selection refer to the displayed occurrences.
        crate::io::xref::apply_native_source_status(&mut entries, tab.ifccad_session.as_ref());
        tab.xref_report = Self::reference_report_rows(&entries);
        let baselines = self
            .xref_ui
            .xref_manager
            .refresh_entries(doc, entries, &host_name, &host_path);
        for (key, mtime) in baselines {
            tab.xref_stat_cache.insert(key, mtime);
        }
        tab.xref_stat_cache
            .remember_missing_drawings(&self.xref_ui.xref_manager.entries);
        // A clean rescan clears the open-time missing notice.
        if !self
            .xref_ui.xref_manager
            .entries
            .iter()
            .any(|e| e.status == crate::io::xref_model::RefStatus::NotFound)
        {
            tab.xref_missing = 0;
        }
        self.xref_ui.xref_manager.update_filter();
        self.xref_ui.xref_manager.source_edit_revision = revision;
        self.sync_ifc_reference_review();
    }

    /// Re-scan when the palette is open but showing another tab's drawing or
    /// the active drawing changed since the last scan (CLI/palette mutation,
    /// XOPEN-return edit, undo/redo — all bump `edit_revision`). Cheap:
    /// `collect_entries` stats files without re-parsing the host.
    pub(crate) fn refresh_xref_manager_if_stale(&mut self) {
        if !self.dock_panel_visible(crate::ui::dock::PanelId::ExternalReferences) {
            return;
        }
        let i = self.active_tab;
        if self.xref_ui.xref_manager.source_tab_id != Some(self.tabs[i].id)
            || self.xref_ui.xref_manager.source_edit_revision != self.tabs[i].edit_revision
        {
            self.refresh_xref_manager();
        }
    }

    fn reference_report_rows(
        entries: &[crate::io::xref_model::ReferenceEntry],
    ) -> Vec<(String, String, &'static str)> {
        entries
            .iter()
            .map(|e| {
                (
                    e.name.clone(),
                    e.saved_path.clone(),
                    crate::app::control::ref_status_name(e.status),
                )
            })
            .collect()
    }

    /// Rebuild the automation-visible reference report (`state.xrefs`) from
    /// the live drawing: the same entries, session sets and stat baselines
    /// the Reference Manager scans, so a status query after an unload, a
    /// reload or a source file disappearing reports what the palette would
    /// show. Returns the entries so a caller that needs them (the `XREF ?`
    /// list) does not stat the same files twice.
    pub(crate) fn refresh_xref_report(
        &mut self,
        i: usize,
    ) -> Vec<crate::io::xref_model::ReferenceEntry> {
        let base_dir: std::path::PathBuf = self.tabs[i]
            .current_path
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let mut entries = crate::io::xref::collect_entries_with_prev(
            &self.tabs[i].scene.session.document,
            &base_dir,
            self.tabs[i].xref_unloaded.as_set(),
            &self.tabs[i].xref_stat_cache.0,
        );
        crate::io::xref::apply_native_source_status(
            &mut entries,
            self.tabs[i].ifccad_session.as_ref(),
        );
        self.tabs[i]
            .xref_stat_cache
            .remember_missing_drawings(&entries);
        self.tabs[i].xref_report = Self::reference_report_rows(&entries);
        self.tabs[i].xref_missing = entries
            .iter()
            .filter(|e| e.status == crate::io::xref_model::RefStatus::NotFound)
            .count();
        entries
    }

    /// Shared post-mutation sequence for reference ops (CLI + palette):
    /// repopulate scene caches, mirror xref layers into the Layers panel,
    /// and mark the tab dirty. Both call sites use it so the 5-line
    /// sequence cannot drift.
    /// Reload raster image references: drop their session unload flag and
    /// load-time baseline, forget decoded pixels so each file is read again
    /// (a new path or an edited file), and repopulate the image models.
    pub(crate) fn reload_image_refs(&mut self, i: usize, keys: &[u64]) {
        for key in keys {
            self.tabs[i].xref_unloaded.remove(key);
            self.tabs[i].xref_stat_cache.remove(key);
        }
        crate::scene::model::image_model::clear_image_cache();
        self.post_image_ref_op(i);
    }

    /// [`Self::post_ref_op`] for a change that touches raster images only
    /// (an image's path, an image reload): the image models are rebuilt and
    /// the reference report follows, but the drawing's hatches and meshes,
    /// which no image change reaches, are left as they are. On a large
    /// drawing their rebuild is most of the wait.
    pub(crate) fn post_image_ref_op(&mut self, i: usize) {
        self.check_servers(i);
        self.resolve_image_paths(i);
        let tab = &mut self.tabs[i];
        let unloaded = &tab.xref_unloaded;
        let hidden = |entity: &document::EntityType| match entity {
            document::EntityType::RasterImage(image) => image
                .definition_handle
                .is_some_and(|key| unloaded.is_unloaded(key.value())),
            document::EntityType::Underlay(underlay) => {
                unloaded.is_unloaded(underlay.definition_handle.value())
            }
            _ => false,
        };
        tab.scene.refresh_images_in_place(hidden);
        self.tabs[i].dirty = true;
        self.refresh_xref_report(i);
        if i == self.active_tab {
            self.refresh_properties();
        }
    }

    /// An image path set since the drawing opened is stored as written
    /// (often relative): resolve it against the drawing's folder, as
    /// opening does, inside the step that changed it.
    fn resolve_image_paths(&mut self, i: usize) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let base_dir = self.tabs[i]
                .current_path
                .as_deref()
                .and_then(std::path::Path::parent)
                .map(std::path::Path::to_path_buf);
            crate::io::resolve_image_references(
                &mut self.tabs[i].scene.session.document,
                base_dir.as_deref(),
            );
        }
    }

    /// Rebuild the image models, leaving out the images unloaded this session.
    fn populate_shown_images(&mut self, i: usize) {
        self.tabs[i].scene.populate_images_from_document();
        // Image/PDF unload is intentionally session-only (the file formats do
        // not persist an unloaded bit), so keep their source entities but
        // remove their decoded render models.  A reload repopulates the cache
        // after clearing the corresponding session key.
        let hidden_images: Vec<document::types::Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::RasterImage(image)
                    if image
                        .definition_handle
                        .is_some_and(|key| self.tabs[i].xref_unloaded.is_unloaded(key.value())) =>
                {
                    Some(entity.common().handle)
                }
                document::EntityType::Underlay(underlay)
                    if self.tabs[i]
                        .xref_unloaded
                        .is_unloaded(underlay.definition_handle.value()) =>
                {
                    Some(entity.common().handle)
                }
                _ => None,
            })
            .collect();
        for handle in hidden_images {
            self.tabs[i].scene.models.images.remove(&handle);
        }
    }

    pub(crate) fn post_ref_op(&mut self, i: usize) {
        self.check_servers(i);
        self.resolve_image_paths(i);
        if let Some(session) = &self.tabs[i].ifccad_session {
            session.invalidate_source_generation();
        }
        self.tabs[i].scene.populate_hatches_from_document();
        self.populate_shown_images(i);
        self.tabs[i].scene.populate_meshes_from_document();
        // A reload re-links dimensions and following lines to the freshly
        // merged xref copies; touching those copies re-measures the
        // dimensions and moves the lines.
        let xref_targets = xref_dimension_targets(&self.tabs[i].scene.session.document);
        if !xref_targets.is_empty() {
            self.tabs[i].scene.bump_entities(&xref_targets);
        }
        let doc = &self.tabs[i].scene.session.document;
        let lost = crate::entities::follow_line::followers(doc)
            .into_iter()
            .filter_map(|line| crate::entities::follow_line::of(doc, line))
            .filter(|follow| crate::scene::follow_line::source_ends(doc, follow).is_none())
            .count();
        if lost > 0 {
            self.command_line
                .push_info(&crate::tr!("follow-line", "missing", count = lost));
        }
        self.refresh_layer_panel();
        self.tabs[i].dirty = true;
        // The reference report the automation surface reads must follow the
        // mutation: an unload, reload, detach or bind changes reference
        // status, and a stale report would answer a status query with the
        // open-time snapshot.
        self.refresh_xref_report(i);
        if i == self.active_tab {
            // The selection often survives these edits — a transform, an
            // attribute change, an erase of other handles — so both surfaces
            // built from it describe geometry the document no longer has
            // unless they are rebuilt here. The panel rebuild carries the
            // grip refresh.
            self.refresh_properties();
        }
    }

    /// Move every unlocked placement of the selected definitions in the
    /// active space. A nested occurrence belongs to another drawing.
    pub(super) fn xref_row_draw_order(
        &mut self,
        id: &crate::ui::window::xref_manager::XrefRowId,
        front: bool,
    ) {
        use crate::io::xref_model::RefKind;
        let i = self.active_tab;
        let manager = &mut self.xref_ui.xref_manager;
        if cfg!(target_arch = "wasm32") || manager.source_tab_id != Some(self.tabs[i].id) {
            return;
        }
        let eligible = |e: &crate::io::xref_model::ReferenceEntry| {
            e.parent_key.is_none()
                && matches!(
                    e.kind,
                    RefKind::DwgXref | RefKind::Image | RefKind::Underlay
                )
        };
        if !manager
            .row_index(id)
            .and_then(|n| manager.entries.get(n))
            .is_some_and(eligible)
        {
            return;
        }
        manager.right_click_select(id);
        manager.row_flyout = Default::default();
        let definitions: rustc_hash::FxHashSet<_> = manager
            .selected
            .iter()
            .filter_map(|index| manager.entries.get(*index))
            .filter(|entry| eligible(entry))
            .map(|entry| Handle::new(entry.key))
            .collect();
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let space = scene.interaction_block_handle();
        let placements: Vec<_> = doc
            .entities()
            .filter_map(|entity| {
                let common = entity.common();
                if common.owner_handle != space
                    && !(common.owner_handle.is_null()
                        && space == doc.header.model_space_block_handle)
                {
                    return None;
                }
                let definition = match entity {
                    AcadEntityType::Insert(ins) => doc.block_records.get(&ins.block_name)?.handle,
                    AcadEntityType::RasterImage(image) => image.definition_handle?,
                    AcadEntityType::Underlay(underlay) => underlay.definition_handle,
                    _ => return None,
                };
                (definitions.contains(&definition) && !scene.is_layer_locked(common.handle))
                    .then_some(common.handle)
            })
            .collect();
        if placements.is_empty() {
            self.command_line
                .push_info(crate::t!("No objects selected").as_ref());
            return;
        }
        self.push_undo_snapshot(i, "DRAWORDER");
        if self
            .apply_draw_order(i, &placements, Some(front), None)
            .is_none()
        {
            self.discard_last_undo_entry(i);
        }
    }

    /// Execute a toolbar [`XrefPaletteOp`] on the palette's actionable
    /// selection. Same engine fns as the CLI arms, batched with per-item
    /// report lines in the CLI wording; finishes with [`post_ref_op`] plus
    /// a palette rescan (mirror of the CLI post-op sequence).
    pub(crate) fn xref_manager_op(&mut self, op: crate::ui::window::xref_manager::XrefPaletteOp) {
        self.xref_rows_op(op, self.xref_reload_selection());
    }

    /// XLA targets a single occurrence, independent of the palette selection.
    /// Resolve it by key only after confirmation, keeping inspection disk-free.
    pub(in crate::app) fn unload_picked_reference(&mut self, key: crate::io::xref_model::UnloadKey) {
        use crate::io::xref_model::UnloadKey;
        use crate::ui::window::xref_manager::XrefPaletteOp;

        let tab = &self.tabs[self.active_tab];
        let manager = &self.xref_ui.xref_manager;
        if manager.source_tab_id != Some(tab.id) || manager.source_edit_revision != tab.edit_revision {
            self.refresh_xref_manager();
        }
        let (id, nested) = match key {
            UnloadKey::Direct(id) => (id, false),
            UnloadKey::Nested(id) => (id, true),
        };
        let Some(entry) = self.xref_ui.xref_manager.entries.iter()
            .find(|e| e.key == id && e.parent_key.is_some() == nested)
        else {
            self.command_line.push_error(crate::t!("XREF: no loaded reference with that key.").as_ref());
            return;
        };
        self.xref_rows_op(XrefPaletteOp::Unload, vec![(id, entry.name.clone(), entry.kind, nested)]);
    }

    fn xref_rows_op(
        &mut self,
        op: crate::ui::window::xref_manager::XrefPaletteOp,
        picked: Vec<PickedRow>,
    ) {
        if cfg!(target_arch = "wasm32") {
            self.command_line.push_error(
                crate::t!(
                    "Reference changes are not available on web — the reference list is read-only."
                )
                .as_ref(),
            );
            return;
        }
        use crate::ui::window::xref_manager::XrefPaletteOp;
        use crate::io::xref_model::RefType;
        // The row menu names the bind type it wants; Bind follows BINDTYPE.
        let bind_insert = match op {
            XrefPaletteOp::BindAs(insert) => insert,
            _ => self.prefs.bind_type == 1,
        };
        let i = self.active_tab;
        if picked.is_empty() {
            self.command_line
                .push_info(crate::t!("Select a reference first.").as_ref());
            return;
        }
        if matches!(op, XrefPaletteOp::Unload | XrefPaletteOp::Reload)
            && picked.iter().all(|(_, _, _, nested)| *nested)
        {
            self.toggle_nested_drawings(i, &picked, matches!(op, XrefPaletteOp::Unload));
            return;
        }
        let needs_host = matches!(
            op,
            XrefPaletteOp::Reload | XrefPaletteOp::Bind | XrefPaletteOp::BindAs(_)
        ) && self
            .reference_dir(i, |entry| picked.iter().any(|(key, ..)| *key == entry.key))
            .is_none()
            || matches!(op, XrefPaletteOp::Pathtype(_)) && self.tabs[i].current_path.is_none();
        let host: Option<std::path::PathBuf> = self.tabs[i].current_path.clone();
        if needs_host {
            self.command_line.push_error(
                crate::t!("XREF  Save the drawing first to resolve relative XREF paths.").as_ref(),
            );
            return;
        }
        let label = match op {
            XrefPaletteOp::Open => "XREF-OPEN",
            XrefPaletteOp::Detach => "XREF-DETACH",
            XrefPaletteOp::Unload => "XREF-UNLOAD",
            XrefPaletteOp::Reload => "XREF-RELOAD",
            XrefPaletteOp::Bind | XrefPaletteOp::BindAs(_) => "XREF-BIND",
            XrefPaletteOp::Overlay | XrefPaletteOp::SetRefType(RefType::Overlay) => "XREF-OVERLAY",
            XrefPaletteOp::Attach | XrefPaletteOp::SetRefType(RefType::Attach) => "XREF-ATTACH",
            XrefPaletteOp::Pathtype(_) => "XREF-PATHTYPE",
        };
        self.push_undo_snapshot(i, label);
        let mut done = 0usize;
        match op {
            XrefPaletteOp::Detach => {
                done += self.detach_rows(i, &picked);
            }
            XrefPaletteOp::Unload => {
                done += self.unload_rows(i, &picked);
            }
            XrefPaletteOp::Reload => {
                done += self.reload_rows(i, &picked, host.as_deref());
            }
            XrefPaletteOp::Overlay | XrefPaletteOp::SetRefType(RefType::Overlay) => {
                done += self.overlay_rows(i, &picked);
            }
            XrefPaletteOp::Attach | XrefPaletteOp::SetRefType(RefType::Attach) => {
                done += self.attach_rows(i, &picked);
            }
            XrefPaletteOp::Bind | XrefPaletteOp::BindAs(_) => {
                done += self.bind_rows(i, &picked, host.as_deref(), bind_insert);
            }
            XrefPaletteOp::Pathtype(pathtype) => {
                done += self.set_path_type_of_rows(i, &picked, host, pathtype);
            }
            XrefPaletteOp::Open => {
                // Handled in update/mod.rs XrefRowOp dispatch (navigation), not here.
            }
        }
        if done > 0 {
            self.post_ref_op(i);
        } else {
            self.discard_last_undo_entry(i);
        }
        self.refresh_xref_manager();
    }

    /// Store the paths of the picked references another way. Gives how many changed.
    fn set_path_type_of_rows(
        &mut self,
        i: usize,
        picked: &[PickedRow],
        host: Option<std::path::PathBuf>,
        pathtype: crate::io::xref_model::Pathtype,
    ) -> usize {
        let mut done = 0usize;
        let host = host.unwrap_or_else(|| std::path::PathBuf::from("."));
        let files = self.tabs[i].reference_files();
        for (key, name, _, is_nested) in picked {
            if *is_nested {
                self.command_line.push_error(crate::tf!(
                    "XREF: cannot set path type for nested reference '{}'. Set it in its host drawing.",
                    name
                ).as_ref());
                continue;
            }
            match crate::io::xref::apply_pathtype(
                &mut self.tabs[i].scene.session.document,
                *key,
                pathtype,
                &host,
            ) {
                Ok(_) => {
                    self.command_line.push_output(
                        crate::tf!("XREF: Path set for \"{}\" — Reload to apply.", name)
                            .as_ref(),
                    );
                    done += 1;
                }
                Err(msg) => self.command_line.push_error(msg.as_str()),
            }
        }
        self.tabs[i].mark_moved_references(&files);
        done
    }

    /// Bind the picked references into the drawing. Gives how many changed.
    fn bind_rows(
        &mut self,
        i: usize,
        picked: &[PickedRow],
        host: Option<&std::path::Path>,
        bind_insert: bool,
    ) -> usize {
        let mut done = 0usize;
        let base_dir: std::path::PathBuf = host
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let host_dir = self.bind_dir(i);
        for (key, name, _, is_nested) in picked {
            if *is_nested {
                self.command_line.push_error(
                    crate::tf!(
                    "XREF: cannot bind nested reference '{}'. Bind it in its host drawing.",
                    name
                )
                    .as_ref(),
                );
                continue;
            }
            match crate::io::xref::bind_reference_as(
                &mut self.tabs[i].scene.session.document,
                *key,
                &base_dir,
                &host_dir,
                bind_insert,
            ) {
                Ok(outcome) => {
                    if outcome.unremapped == 0 {
                        self.command_line.push_output(
                            crate::tf!("XREF: bound \"{}\".", outcome.name).as_ref(),
                        );
                    } else {
                        self.command_line.push_output(crate::tf!(
                            "XREF: bound \"{}\" with {} unremapped style handles (see bind limitations).",
                            outcome.name, outcome.unremapped
                        ).as_ref());
                    }
                    self.tabs[i].xref_unloaded.remove(key);
                    self.tabs[i].xref_stat_cache.remove(key);
                    done += 1;
                }
                Err(msg) => self.command_line.push_error(msg.as_str()),
            }
        }
        done
    }

    /// Make the picked references attachments. Gives how many changed.
    fn attach_rows(&mut self, i: usize, picked: &[PickedRow]) -> usize {
        let mut done = 0usize;
        for (key, name, _, is_nested) in picked {
            if *is_nested {
                self.command_line.push_error(crate::tf!(
                    "XREF: cannot attach nested reference '{}'. Attach it in its host drawing.",
                    name
                ).as_ref());
                continue;
            }
            match crate::io::xref::set_ref_type(
                &mut self.tabs[i].scene.session.document,
                *key,
                crate::io::xref_model::RefType::Attach,
            ) {
                Ok(name) => {
                    self.command_line.push_output(
                        crate::tf!("XREF: \"{}\" set to Attach.", name).as_ref(),
                    );
                    done += 1;
                }
                Err(msg) => self.command_line.push_error(msg.as_str()),
            }
        }
        done
    }

    /// Make the picked references overlays. Gives how many changed.
    fn overlay_rows(&mut self, i: usize, picked: &[PickedRow]) -> usize {
        let mut done = 0usize;
        for (key, name, _, is_nested) in picked {
            if *is_nested {
                self.command_line.push_error(crate::tf!(
                    "XREF: cannot overlay nested reference '{}'. Overlay it in its host drawing.",
                    name
                ).as_ref());
                continue;
            }
            match crate::io::xref::set_ref_type(
                &mut self.tabs[i].scene.session.document,
                *key,
                crate::io::xref_model::RefType::Overlay,
            ) {
                Ok(name) => {
                    self.command_line.push_output(
                        crate::tf!("XREF: \"{}\" set to Overlay.", name).as_ref(),
                    );
                    done += 1;
                }
                Err(msg) => self.command_line.push_error(msg.as_str()),
            }
        }
        done
    }

    /// Load the picked references again. Gives how many changed.
    pub(super) fn reload_rows(
        &mut self,
        i: usize,
        picked: &[PickedRow],
        host: Option<&std::path::Path>,
    ) -> usize {
        let mut done = 0usize;
        self.check_servers_again(i);
        let base_dir: std::path::PathBuf = host
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        // Drawing references only: image/PDF rows keep their flags
        // untouched and report per-entry (their names never match the
        // DWG-only `XrefInfo` list, so matching after the flag clear
        // would spuriously report no-match).
        let dwg_picked: Vec<(u64, String)> = picked
            .iter()
            .filter(|(_, _, kind, is_nested)| {
                if *is_nested {
                    return false;
                }
                *kind == crate::io::xref_model::RefKind::DwgXref
            })
            .map(|(key, name, _, _)| (*key, name.clone()))
            .collect();
        done += self.reload_other_rows(i, picked);
        let handles: rustc_hash::FxHashSet<document::types::Handle> = self.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .filter(|br| dwg_picked.iter().any(|(key, _)| *key == br.handle.value()))
            .map(|br| br.handle)
            .collect();
        let xref_session = self.tabs[i].ifccad_session.clone();
        let (infos, upgrades) = crate::io::xref::resolve_xrefs_for_keys_with_ifc_upgrades(
            &mut self.tabs[i].scene.session.document,
            &base_dir,
            &handles,
            xref_session.as_ref(),
        );
        let reload_keys: Vec<_> = dwg_picked.iter().map(|(key,_)|*key).collect();
        self.finish_xref_reload_flags(i, &reload_keys, &upgrades, &infos);
        // Targeted reload updates baselines only for selected rows.
        {
            let fresh = crate::io::xref::collect_entries_with_prev(
                &self.tabs[i].scene.session.document,
                &base_dir,
                self.tabs[i].xref_unloaded.as_set(),
                &self.tabs[i].xref_stat_cache.0,
            );
            for e in &fresh {
                if !dwg_picked.iter().any(|(key, _)| *key == e.key) {
                    continue;
                }
                if e.status == crate::io::xref_model::RefStatus::Loaded {
                    if let Some(m) = e.modified {
                        self.tabs[i].xref_stat_cache.insert(e.key, m);
                    }
                }
            }
        }
        for (_, name) in &dwg_picked {
            match infos.iter().find(|n| n.name.eq_ignore_ascii_case(name)) {
                Some(info) => {
                    self.report_xref_status(info);
                    if matches!(info.status,crate::io::xref::XrefStatus::Loaded|crate::io::xref::XrefStatus::Recovered) {done += 1;}
                }
                None => self.command_line.push_error(
                    crate::tf!("XREF: no references match '{}'.", name).as_ref(),
                ),
            }
        }
        done
    }

    /// Unload the picked references. Gives how many changed.
    fn unload_rows(&mut self, i: usize, picked: &[PickedRow]) -> usize {
        let mut done = 0usize;
        for (key, name, _, is_nested) in picked {
            if *is_nested {
                self.command_line.push_error(crate::tf!(
                    "XREF: cannot unload nested reference '{}'. Unload it in its host drawing.",
                    name
                ).as_ref());
                continue;
            }
            match crate::io::xref::unload_reference(&mut self.tabs[i].scene.session.document, *key)
            {
                Ok(name) => {
                    self.command_line
                        .push_output(crate::tf!("XREF: unloaded \"{}\".", name).as_ref());
                    self.tabs[i].xref_unloaded.add(*key);
                    done += 1;
                }
                Err(msg) => self.command_line.push_error(msg.as_str()),
            }
        }
        self.tabs[i].scene.reseed_underlays();
        // Point clouds redraw as unloaded (box and saved path).
        self.tabs[i].scene.bump_geometry();
        done
    }

    /// Detach the picked references. Gives how many changed.
    fn detach_rows(&mut self, i: usize, picked: &[PickedRow]) -> usize {
        let mut done = 0usize;
        for (key, name, _, is_nested) in picked {
            if *is_nested {
                self.command_line.push_error(crate::tf!(
                    "XREF: cannot detach nested reference '{}'. Detach it in its host drawing.",
                    name
                ).as_ref());
                continue;
            }
            match crate::io::xref::detach_reference(&mut self.tabs[i].scene.session.document, *key)
            {
                Ok(name) => {
                    self.command_line
                        .push_output(crate::tf!("XREF: detached \"{}\".", name).as_ref());
                    self.tabs[i].xref_unloaded.remove(key);
                    self.tabs[i].xref_stat_cache.remove(key);
                    done += 1;
                }
                Err(msg) => self.command_line.push_error(msg.as_str()),
            }
        }
        done
    }

    /// The folder that the paths of the references `used` picks start from:
    /// that of the drawing. An unsaved drawing has none, so `None` when one of
    /// them stores a relative path; full paths need no folder.
    pub(crate) fn reference_dir(
        &self,
        i: usize,
        used: impl Fn(&crate::io::xref_model::ReferenceEntry) -> bool,
    ) -> Option<std::path::PathBuf> {
        let tab = &self.tabs[i];
        if let Some(path) = &tab.current_path {
            return path.parent().map(std::path::Path::to_path_buf);
        }
        let here = std::path::PathBuf::from(".");
        crate::io::xref::collect_entries_with_prev(
            &tab.scene.session.document,
            &here,
            tab.xref_unloaded.as_set(),
            &tab.xref_stat_cache.0,
        )
        .iter()
        .filter(|entry| entry.parent_key.is_none() && used(entry))
        .all(|entry| crate::io::xref_model::is_full_path(&entry.saved_path))
        .then_some(here)
    }

    /// The folder that a bind copies pictures to: that of the drawing, or an
    /// empty path for an unsaved one. A drawing opened by its bare file name
    /// is in the current folder.
    pub(crate) fn bind_dir(&self, i: usize) -> std::path::PathBuf {
        match self.tabs[i].current_path.as_deref().map(std::path::Path::parent) {
            None => std::path::PathBuf::new(),
            Some(Some(dir)) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
            Some(_) => std::path::PathBuf::from("."),
        }
    }

    /// One root per operation keeps session changes atomic. A nested key
    /// hashes the entire chain, so a sibling drawing keeps its own copy.
    fn toggle_nested_drawings(
        &mut self,
        i: usize,
        picked: &[PickedRow],
        hide: bool,
    ) {
        use crate::io::xref_model::{RefKind, RefStatus, UnloadKey};
        let Some(path) = self.tabs[i].current_path.clone() else {
            self.command_line.push_error(crate::t!("XREF  Save the drawing first to resolve relative XREF paths.").as_ref());
            return;
        };
        let Some(base) = path.parent() else { return };
        let entries = &self.xref_ui.xref_manager.entries;
        let mut root = None;
        let mut next = self.tabs[i].xref_unloaded.clone();
        for (key, name, kind, _) in picked {
            let Some(entry) = entries.iter().find(|e| e.key == *key && e.parent_key.is_some()) else {
                return;
            };
            let state = UnloadKey::Nested(*key);
            if !matches!(kind, RefKind::DwgXref | RefKind::Image)
                || (hide && !matches!(entry.status, RefStatus::Loaded | RefStatus::Stale))
                || (!hide && !next.is_unloaded_key(state))
            {
                self.command_line.push_error(crate::tf!("Cannot change nested reference '{}' in this session.", name).as_ref());
                return;
            }
            let mut parent = entry;
            for _ in 0..entries.len() {
                let Some(id) = parent.parent_key else { break };
                let Some(found) = entries.iter().find(|e| e.key == id) else { return };
                parent = found;
            }
            if parent.parent_key.is_some() || root.is_some_and(|r| r != parent.key) {
                self.command_line.push_error(crate::t!("Select nested drawings under one parent.").as_ref());
                return;
            }
            root = Some(parent.key);
            if hide { next.add_key(state); } else { next.remove_key(&state); }
        }
        let Some(root) = root else { return };
        let dirty = self.tabs[i].dirty;
        self.push_undo_snapshot(i, if hide { "XREF-UNLOAD" } else { "XREF-RELOAD" });
        match crate::io::xref::refresh_nested_dwg(&mut self.tabs[i].scene.session.document, base, root, &next) {
            Ok(()) => {
                self.tabs[i].xref_unloaded = next;
                self.tabs[i].scene.bump_geometry();
                self.tabs[i].scene.reseed_underlays();
                self.post_ref_op(i);
                self.tabs[i].dirty = dirty;
            }
            Err(error) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&error);
            }
        }
        self.refresh_xref_manager();
    }

    pub(crate) fn xref_reload_selection(&self) -> Vec<PickedRow> {
        let picked: Vec<PickedRow> = {
            let mut idx: Vec<usize> = self.xref_ui.xref_manager.selected.iter().copied().collect();
            idx.sort_unstable();
            idx.iter()
                .filter_map(|idx| {
                    self.xref_ui.xref_manager
                        .entries
                        .get(*idx)
                        .map(|e| (e.key, e.name.clone(), e.kind, e.parent_key.is_some()))
                })
                .collect()
        };
        picked
    }

    /// Reload the picked underlays, images and point clouds; drawing
    /// references are left to the caller.
    pub(crate) fn reload_other_rows(&mut self, i: usize, picked: &[PickedRow]) -> usize {
        use crate::io::xref_model::RefKind;
        for (_, name, _, _) in picked.iter().filter(|row| row.3) {
            self.command_line.push_error(crate::tf!(
                "XREF: cannot reload nested reference '{}'. Reload it in its host drawing.",
                name
            ).as_ref());
        }
        let keys = |wanted: RefKind| -> Vec<u64> {
            picked.iter().filter(|(_, _, kind, nested)| !nested && *kind == wanted).map(|row| row.0).collect()
        };
        let mut done = self.reload_underlay_refs(i, &keys(RefKind::Underlay));
        let clouds = keys(RefKind::PointCloud);
        for key in &clouds {
            // A point cloud reloads by setting its definition loaded.
            crate::io::xref::set_point_cloud_loaded(
                &mut self.tabs[i].scene.session.document,
                document::types::Handle::new(*key),
                true,
            );
            self.tabs[i].xref_unloaded.remove(key);
            self.tabs[i].xref_stat_cache.remove(key);
        }
        if !clouds.is_empty() {
            self.tabs[i].scene.bump_geometry();
            done += clouds.len();
        }
        let images = keys(RefKind::Image);
        if !images.is_empty() {
            self.reload_image_refs(i, &images);
            done += images.len();
        }
        done
    }

    /// Reload underlays: loaded again, and their files read anew. A file
    /// that is gone keeps showing what was read from it.
    pub(crate) fn reload_underlay_refs(&mut self, i: usize, keys: &[u64]) -> usize {
        use document::objects::ObjectType;
        let mut files: Vec<String> = Vec::new();
        let mut done = 0;
        for key in keys {
            let handle = document::types::Handle::new(*key);
            if let Some(ObjectType::UnderlayDefinition(def)) =
                self.tabs[i].scene.session.document.objects.get_mut(&handle)
            {
                def.unloaded = false;
                files.push(def.file_path.clone());
                done += 1;
            }
            self.tabs[i].xref_unloaded.remove(key);
        }
        if done == 0 {
            return 0;
        }
        files.sort_unstable();
        files.dedup();
        // In the browser the picked bytes are all there is.
        #[cfg(not(target_arch = "wasm32"))]
        {
            use crate::scene::model::pdf_raster;
            let base_dir = self.bind_dir(i);
            for stored in &files {
                let Some(found) = crate::io::xref::resolve_path(stored, &base_dir) else { continue };
                pdf_raster::forget(stored);
                if found != std::path::Path::new(stored) || found.is_relative() {
                    if let Ok(bytes) = std::fs::read(&found) {
                        pdf_raster::register_source(stored, std::sync::Arc::new(bytes));
                    }
                }
            }
        }
        // Every page of a file is read again with it, whichever row was picked.
        let tab = &mut self.tabs[i];
        for (handle, object) in tab.scene.session.document.objects.iter() {
            if matches!(object, ObjectType::UnderlayDefinition(def) if files.contains(&def.file_path)) {
                tab.xref_stat_cache.remove(&handle.value());
            }
        }
        tab.scene.reseed_underlays();
        done
    }

    /// The part of a Reload All that is no drawing: every underlay, image
    /// and point cloud of drawing `i`.
    pub(crate) fn reload_file_refs(&mut self, i: usize) {
        use crate::io::xref_model::RefKind;
        let Some(base_dir) = self.reference_dir(i, |_| true) else { return };
        let rows: Vec<_> = crate::io::xref::collect_entries_with_prev(
            &self.tabs[i].scene.session.document,
            &base_dir,
            self.tabs[i].xref_unloaded.as_set(),
            &self.tabs[i].xref_stat_cache.0,
        )
        .into_iter()
        .filter(|e| e.kind != RefKind::DwgXref && e.parent_key.is_none())
        .map(|e| (e.key, e.name, e.kind, false))
        .collect();
        self.reload_file_rows(i, &rows);
    }

    /// Reload `rows`, none of them a drawing, as one step.
    pub(crate) fn reload_file_rows(&mut self, i: usize, rows: &[PickedRow]) {
        if rows.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, "XREF-RELOAD");
        if self.reload_other_rows(i, rows) > 0 {
            self.post_image_ref_op(i);
        } else {
            self.discard_last_undo_entry(i);
        }
    }

    /// Reload every direct drawing reference (toolbar Reload All). Same
    /// engine path as `XRELOAD`: undo snapshot, session flags cleared,
    /// full resolve, per-ref report, stat baselines refreshed.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn xref_manager_reload_all(&mut self) {
        let i = self.active_tab;
        let Some(base_dir) = self.reference_dir(i, |_| true) else {
            self.command_line.push_error(
                crate::t!("XREF  Save the drawing first to resolve relative XREF paths.").as_ref(),
            );
            return;
        };
        let reload_keys: Vec<u64> = crate::io::xref::collect_entries_with_prev(
            &self.tabs[i].scene.session.document,
            &base_dir,
            self.tabs[i].xref_unloaded.as_set(),
            &self.tabs[i].xref_stat_cache.0,
        )
        .iter()
        .filter(|e| e.kind == crate::io::xref_model::RefKind::DwgXref && e.parent_key.is_none())
        .map(|e| e.key)
        .collect();
        self.push_undo_snapshot(i, "XREF-RELOAD");
        let (infos, upgrades) = crate::io::xref::resolve_xrefs_with_ifc_upgrades(
            &mut self.tabs[i].scene.session.document,
            &base_dir,
        );
        self.finish_xref_reload_flags(i, &reload_keys, &upgrades, &infos);
        let reloaded=infos.iter().any(|info|matches!(info.status,crate::io::xref::XrefStatus::Loaded|crate::io::xref::XrefStatus::Recovered));
        if !reloaded {self.discard_last_undo_entry(i);}
        let fresh = crate::io::xref::collect_entries_with_prev(
            &self.tabs[i].scene.session.document,
            &base_dir,
            self.tabs[i].xref_unloaded.as_set(),
            &self.tabs[i].xref_stat_cache.0,
        );
        for e in &fresh {
            if e.status == crate::io::xref_model::RefStatus::Loaded {
                if let Some(m) = e.modified {
                    self.tabs[i].xref_stat_cache.insert(e.key, m);
                }
            }
        }
        for info in &infos {
            self.report_xref_status(info);
        }
        if reloaded {
            self.tabs[i].xref_unloaded.0.retain(|key| matches!(key, crate::io::xref_model::UnloadKey::Direct(_)));
            self.post_ref_op(i);
        }
        self.refresh_xref_manager();
    }
}

/// The block (record and name) when `model` holds nothing but one plain
/// reference to it and it is dynamic or the drawing's namesake `name`. A changed
/// dynamic reference shows an anonymous copy; its definition counts.
fn sole_reference(doc: &document::Document, model: Handle, name: &str) -> Option<(Handle, String)> {
    let members = crate::scene::block_authoring::members(doc, model);
    let [reference] = members.as_slice() else {
        return None;
    };
    let Some(AcadEntityType::Insert(insert)) = doc.get_entity(*reference) else {
        return None;
    };
    let plain = insert.rotation == 0.0
        && [insert.x_scale(), insert.y_scale(), insert.z_scale()] == [1.0; 3]
        && !insert.is_array()
        && insert.normal == document::types::Vector3::UNIT_Z;
    let shown = doc
        .dynamic_definition_for_insert(*reference)
        .or_else(|| doc.block_records.get(&insert.block_name).map(|record| record.handle))?;
    let block = doc.block_records.iter().find(|record| record.handle == shown)?;
    let stands_for_it = plain
        && (block.name.eq_ignore_ascii_case(name)
            || crate::scene::block_authoring::export_graph(doc, shown).is_some());
    stands_for_it.then(|| (shown, block.name.clone()))
}

#[cfg(test)]
mod tests;

/// Xref copies a dimension association or a following line points at, as
/// modified changes.
fn xref_dimension_targets(
    doc: &document::Document,
) -> Vec<(document::types::Handle, crate::scene::ChangeKind)> {
    use document::objects::{AssociativeData, ObjectType};
    let xref_blocks: rustc_hash::FxHashSet<document::types::Handle> = doc
        .block_records
        .iter()
        .filter(|br| br.flags.is_xref || br.flags.is_xref_overlay)
        .map(|br| br.handle)
        .collect();
    if xref_blocks.is_empty() {
        return Vec::new();
    }
    let mut targets: Vec<_> = doc
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Associative(object) => match &object.data {
                AssociativeData::DimensionAssociation(association) => Some(association),
                _ => None,
            },
            _ => None,
        })
        .flat_map(|association| association.references.iter().flatten())
        .flat_map(|reference| {
            reference
                .xrefs
                .iter()
                .chain(&reference.intersection_objects)
        })
        .filter(|handle| {
            doc.get_entity(**handle)
                .is_some_and(|entity| xref_blocks.contains(&entity.common().owner_handle))
        })
        .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
        .collect();
    targets.extend(
        crate::entities::follow_line::followers(doc)
            .into_iter()
            .filter_map(|line| crate::entities::follow_line::of(doc, line))
            .filter_map(|follow| follow.chain().last().copied())
            .filter(|handle| doc.get_entity(*handle).is_some())
            .map(|handle| (handle, crate::scene::ChangeKind::Modified)),
    );
    targets.sort_by_key(|(handle, _)| handle.value());
    targets.dedup();
    targets
}
