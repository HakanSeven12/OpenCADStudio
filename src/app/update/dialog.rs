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
                        path,
                        version,
                        crate::app::SavePurpose::Manual,
                        continuation,
                        false,
                        true,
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
        let model_br = doc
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
            .unwrap_or(document::Handle::NULL);
        // A drawing holding nothing but a reference to a dynamic block, or to
        // the block it is named after, stands for that block: its members come
        // in under the drawing's name, parameters and states included, not a
        // block around it that hides them (#6308).
        let own_block = sole_reference(&doc, model_br, stem.trim());
        let model_br = own_block.as_ref().map_or(model_br, |(record, _)| *record);
        let mut entities: Vec<document::EntityType> = if model_br.is_null() {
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
        };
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
            entity.common_mut().xdictionary_handle = None;
            if let document::EntityType::Insert(ins) = entity {
                for att in &mut ins.attributes {
                    att.common.xdictionary_handle = None;
                }
            }
        }
        // Capture the imported file's nested block definitions once. When a
        // name collides with a block already in the active drawing, we must
        // *preserve both*: keep the destination's block and import the file's
        // under a unique name, then re-point every INSERT at the renamed one —
        // otherwise a nested reference silently resolves to the destination's
        // unrelated definition. (#135-style collision, but for file imports.)
        let mut defs = deps.blocks.clone();
        let mut rename_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        // Reserve every destination block name plus every imported dependency
        // name, so importing a source file that itself holds "Door" and
        // "Door (2)" cannot generate a colliding second "Door (2)".
        let mut reserved: rustc_hash::FxHashSet<String> = rustc_hash::FxHashSet::default();
        for existing in self.tabs[i].scene.session.document.block_records.names() {
            reserved.insert(existing.to_string());
        }
        for def in &defs {
            reserved.insert(def.name.clone());
        }
        // The new block's own name is taken too: a nested definition of that
        // name would be a block inside itself (#6308).
        reserved.insert(name.clone());
        for def in &defs {
            // Keep the name only if it is truly unused in the active drawing.
            let used_in_dest = def.name.eq_ignore_ascii_case(&name)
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
        deps.toolset.rename_blocks(|name| rename_map.get(name).cloned());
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
        for def in &mut defs {
            if let Some(new_name) = rename_map.get(&def.name) {
                def.name = new_name.clone();
            }
        }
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
            // The graph is in the file's model-space coordinates: keep the
            // geometry there and put the insertion base on the block.
            let scene = &mut self.tabs[i].scene;
            scene.define_block_from_owned_entities(entities, &name, glam::DVec3::ZERO)?;
            let block = scene
                .session.document
                .block_records
                .get(&name)
                .map(|r| r.block_entity_handle);
            if let Some(document::EntityType::Block(block)) =
                block.and_then(|h| scene.session.document.get_entity_mut(h))
            {
                block.base_point = base_point;
            }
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
        }
        if !redefine {
            let named = defs.iter().map(|def| (def.source, def.name.as_str()));
            self.adopt_visibility_parameters(i, &doc, named.chain([(model_br, name.as_str())]));
        }
        // The model-space entities' own graphs come along on fresh handles:
        // a dynamic reference keeps the link to its definition, an
        // annotative object its scale contexts (#4801).
        {
            use crate::app::command_driver::clipboard::{block_record_map, def_copies, recreate_ext_objects};
            use crate::entities::arch::{settle_copies, Copy};
            let document = &mut self.tabs[i].scene.session.document;
            let members = document
                .block_records
                .get(&name)
                .map(|record| crate::scene::block_authoring::members(document, record.handle))
                .unwrap_or_default();
            if members.len() == top_count {
                let mut toolset_copies: Vec<Copy> = toolset_sources
                    .iter()
                    .zip(&members)
                    .map(|(entity, member)| Copy::Entity(entity, *member))
                    .chain(defs.iter().flat_map(|def| def_copies(document, def)))
                    .collect();
                let mut records = block_record_map(document, &defs);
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
                // The other two ways keep the file's own coordinates.
                let to_block = crate::command::EntityTransform::Translate(-base);
                let shift = (!redefine && file_def.is_none()).then_some(&to_block);
                let new_id = crate::scene::block_authoring::new_guid;
                settle_copies(document, &deps.toolset, &toolset_copies, shift, new_id);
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
        picked: Vec<(u64, String, crate::io::xref_model::RefKind, bool)>,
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
                for (key, name, _, is_nested) in &picked {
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
            }
            XrefPaletteOp::Unload => {
                for (key, name, _, is_nested) in &picked {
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
            }
            XrefPaletteOp::Reload => {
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
                done += self.reload_other_rows(i, &picked);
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
            }
            XrefPaletteOp::Overlay | XrefPaletteOp::SetRefType(RefType::Overlay) => {
                for (key, name, _, is_nested) in &picked {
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
            }
            XrefPaletteOp::Attach | XrefPaletteOp::SetRefType(RefType::Attach) => {
                for (key, name, _, is_nested) in &picked {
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
            }
            XrefPaletteOp::Bind | XrefPaletteOp::BindAs(_) => {
                let base_dir: std::path::PathBuf = host
                    .as_ref()
                    .and_then(|p| p.parent().map(|p| p.to_path_buf()))
                    .unwrap_or_else(|| std::path::PathBuf::from("."));
                let host_dir = self.bind_dir(i);
                for (key, name, _, is_nested) in &picked {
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
            }
            XrefPaletteOp::Pathtype(pathtype) => {
                let host = host.unwrap_or_else(|| std::path::PathBuf::from("."));
                for (key, name, _, is_nested) in &picked {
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
        picked: &[(u64, String, crate::io::xref_model::RefKind, bool)],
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

    pub(crate) fn xref_reload_selection(&self) -> Vec<(u64, String, crate::io::xref_model::RefKind, bool)> {
        let picked: Vec<(u64, String, crate::io::xref_model::RefKind, bool)> = {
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
    pub(crate) fn reload_other_rows(&mut self, i: usize, picked: &[(u64, String, crate::io::xref_model::RefKind, bool)]) -> usize {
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
    pub(crate) fn reload_file_rows(&mut self, i: usize, rows: &[(u64, String, crate::io::xref_model::RefKind, bool)]) {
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
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;
    use document::EntityType;

    fn fresh() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A foreign document: the fresh scene's document plus one model-space LINE.
    fn foreign_doc(app: &OpenCADStudio) -> document::Document {
        let mut doc = app.tabs[app.active_tab].scene.session.document.clone();
        let model_br = doc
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
            .expect("fresh document has a model-space block record");
        let mut line = Line::new();
        line.common.owner_handle = model_br;
        line.start = Vector3::new(0.0, 0.0, 0.0);
        line.end = Vector3::new(100.0, 50.0, 0.0);
        doc.add_entity(EntityType::Line(line)).unwrap();
        doc
    }

    #[test]
    fn import_document_as_block_defines_block() {
        let mut app = fresh();
        let doc = foreign_doc(&app);
        let name = app
            .import_document_as_block(doc, "Fixture".to_string())
            .unwrap();
        assert_eq!(name, "Fixture");
        assert!(app.tabs[app.active_tab]
            .scene
            .session.document
            .block_records
            .get("Fixture")
            .is_some());
    }

    #[test]
    fn import_document_as_block_merges_source_only_layer() {
        use document::tables::Layer;

        let mut app = fresh();
        let mut doc = foreign_doc(&app);
        let mut layer = Layer::new("Imported Fixtures");
        layer.handle = doc.allocate_handle();
        doc.layers.add(layer).unwrap();
        let model = doc
            .objects
            .values()
            .find_map(|o| match o {
                document::objects::ObjectType::Layout(l) if l.name == "Model" => {
                    Some(l.block_record)
                }
                _ => None,
            })
            .unwrap();
        let line = doc
            .entities_mut()
            .find(|entity| entity.common().owner_handle == model)
            .unwrap();
        line.common_mut().layer = "Imported Fixtures".to_string();

        app.import_document_as_block(doc, "Fixture".to_string())
            .unwrap();
        assert!(app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .contains("Imported Fixtures"));
    }

    /// Inserting a drawing brings every layer of it, also those nothing is
    /// drawn on yet, with their state and the linetype they name; layers of
    /// the drawing's xrefs stay behind, and a layer the destination already
    /// has keeps the destination's settings.
    #[test]
    fn import_document_as_block_brings_every_layer() {
        use document::tables::{Layer, LineType};

        let mut app = fresh();
        let i = app.active_tab;
        let mut doc = foreign_doc(&app);
        let mut dashed = LineType::new("OCS_TEST_DASHED");
        dashed.handle = doc.allocate_handle();
        let _ = doc.line_types.add(dashed);
        let mut empty = Layer::new("Empty Frozen");
        empty.handle = doc.allocate_handle();
        empty.flags.frozen = true;
        empty.line_type = "OCS_TEST_DASHED".to_string();
        doc.layers.add(empty).unwrap();
        let mut xref = Layer::new("Site|Walls");
        xref.handle = doc.allocate_handle();
        xref.flags.xref_dependent = true;
        doc.layers.add(xref).unwrap();
        let mut shared = Layer::new("Shared");
        shared.handle = doc.allocate_handle();
        shared.flags.frozen = true;
        doc.layers.add(shared).unwrap();
        let mut own = Layer::new("Shared");
        own.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.layers.add(own).unwrap();

        app.import_document_as_block(doc, "Fixture".to_string())
            .unwrap();
        let dest = &app.tabs[i].scene.session.document;
        let layer = dest.layers.get("Empty Frozen").expect("the empty layer comes along");
        assert!(layer.flags.frozen, "with its state");
        assert!(
            dest.line_types.contains("OCS_TEST_DASHED"),
            "the layer's linetype comes with it"
        );
        assert!(!dest.layers.contains("Site|Walls"), "xref layers stay behind");
        assert!(
            !dest.layers.get("Shared").unwrap().flags.frozen,
            "an existing layer keeps the destination's settings"
        );
    }

    /// A foreign document whose model space INSERTs a `Fixture` block, whose
    /// definition itself INSERTs a `Door` block — so the imported `Door` is a
    /// *nested dependency*, not a top-level entity. The `Door` in this file is
    /// unrelated to any `Door` in the destination drawing.
    fn nested_foreign_doc(app: &OpenCADStudio) -> document::Document {
        use document::entities::Insert;
        use document::tables::BlockRecord;
        use document::Handle;
        let mut doc = foreign_doc(app);

        // "Door" block definition: one LINE of geometry.
        let door_h = Handle::new(doc.next_handle());
        let mut door_br = BlockRecord::new("Door");
        door_br.handle = door_h;
        doc.block_records.add(door_br).unwrap();
        let mut door_line = Line::new();
        door_line.start = Vector3::new(0.0, 0.0, 0.0);
        door_line.end = Vector3::new(5.0, 0.0, 0.0);
        door_line.common.owner_handle = door_h;
        doc.add_entity(EntityType::Line(door_line)).unwrap();

        // "Fixture" block definition: INSERTs the nested "Door".
        let fixture_h = Handle::new(doc.next_handle());
        let mut fixture_br = BlockRecord::new("Fixture");
        fixture_br.handle = fixture_h;
        doc.block_records.add(fixture_br).unwrap();
        let mut nested = Insert::new("Door", Vector3::new(2.0, 0.0, 0.0));
        nested.common.owner_handle = fixture_h;
        doc.add_entity(EntityType::Insert(Box::new(nested))).unwrap();

        // Model space references the fixture so the import captures it.
        let model_br = doc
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
            .expect("fresh document has a model-space block record");
        let mut top = Insert::new("Fixture", Vector3::new(0.0, 0.0, 0.0));
        top.common.owner_handle = model_br;
        doc.add_entity(EntityType::Insert(Box::new(top))).unwrap();

        doc
    }

    /// The nested-INSERT's block name inside a defined block record.
    fn nested_insert_target(doc: &document::Document, block: &str) -> Option<String> {
        let br = doc.block_records.get(block)?;
        br.entity_handles
            .iter()
            .find_map(|h| match doc.get_entity(*h)? {
                EntityType::Insert(ins) => Some(ins.block_name.clone()),
                _ => None,
            })
    }

    /// A foreign document whose model space INSERTs a `Fixture` block whose
    /// definition INSERTs `Door (2)`, whose definition in turn INSERTs `Door`.
    /// The file therefore carries *both* `Door` and `Door (2)` as nested deps.
    fn doubly_nested_foreign_doc(app: &OpenCADStudio) -> document::Document {
        use document::entities::Insert;
        use document::tables::BlockRecord;
        use document::Handle;
        let mut doc = foreign_doc(app);

        let door_h = Handle::new(doc.next_handle());
        let mut door_br = BlockRecord::new("Door");
        door_br.handle = door_h;
        doc.block_records.add(door_br).unwrap();
        let mut door_line = Line::new();
        door_line.start = Vector3::new(0.0, 0.0, 0.0);
        door_line.end = Vector3::new(5.0, 0.0, 0.0);
        door_line.common.owner_handle = door_h;
        doc.add_entity(EntityType::Line(door_line)).unwrap();

        let door2_h = Handle::new(doc.next_handle());
        let mut door2_br = BlockRecord::new("Door (2)");
        door2_br.handle = door2_h;
        doc.block_records.add(door2_br).unwrap();
        let mut mid = Insert::new("Door", Vector3::ZERO);
        mid.common.owner_handle = door2_h;
        doc.add_entity(EntityType::Insert(Box::new(mid))).unwrap();

        let fixture_h = Handle::new(doc.next_handle());
        let mut fixture_br = BlockRecord::new("Fixture");
        fixture_br.handle = fixture_h;
        doc.block_records.add(fixture_br).unwrap();
        let mut nested = Insert::new("Door (2)", Vector3::new(2.0, 0.0, 0.0));
        nested.common.owner_handle = fixture_h;
        doc.add_entity(EntityType::Insert(Box::new(nested))).unwrap();

        let model_br = doc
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
            .expect("fresh document has a model-space block record");
        let mut top = Insert::new("Fixture", Vector3::new(0.0, 0.0, 0.0));
        top.common.owner_handle = model_br;
        doc.add_entity(EntityType::Insert(Box::new(top))).unwrap();

        doc
    }

    #[test]
    fn import_reserves_source_names_so_nested_deps_cannot_collide() {
        let mut app = fresh();
        let i = app.active_tab;
        // Source file itself carries "Door" and "Door (2)"; destination already
        // has "Door". The imported "Door" must land on "Door (3)" — NOT steal
        // "Door (2)", which the source file reserves for its own definition.
        let doc = doubly_nested_foreign_doc(&app);
        let mut dest_door = Line::new();
        dest_door.start = Vector3::new(0.0, 0.0, 0.0);
        dest_door.end = Vector3::new(3.0, 3.0, 0.0);
        app.tabs[i]
            .scene
            .define_block_from_owned_entities(
                vec![EntityType::Line(dest_door)],
                "Door",
                glam::DVec3::ZERO,
            )
            .unwrap();

        let _ = app
            .import_document_as_block(doc, "Imported".to_string())
            .unwrap();
        let doc = &app.tabs[i].scene.session.document;
        // The file's own "Door (2)" is kept intact and targets the file's
        // renamed "Door" (now "Door (3)" — "Door (2)" was taken by the source).
        assert_eq!(
            nested_insert_target(doc, "Door (2)"),
            Some("Door (3)".to_string())
        );
        // The file's plain "Door" got bumped to "Door (3)" so both stay distinct.
        assert!(
            doc.block_records.get("Door").is_some(),
            "destination Door preserved"
        );
        assert!(
            doc.block_records.get("Door (2)").is_some(),
            "source Door (2) preserved under its own name"
        );
        assert!(
            doc.block_records.get("Door (3)").is_some(),
            "source Door renamed to Door (3), not Door (2)"
        );
        assert_eq!(
            nested_insert_target(doc, "Fixture"),
            Some("Door (2)".to_string())
        );
    }

    #[test]
    fn import_nested_block_collision_preserves_both_definitions() {
        let mut app = fresh();
        let i = app.active_tab;
        // Build the foreign document from the pristine scene first, so its
        // nested "Door" is genuinely distinct from the destination's.
        let doc = nested_foreign_doc(&app);
        // Destination drawing already has its own, unrelated "Door" block.
        let mut dest_door = Line::new();
        dest_door.start = Vector3::new(0.0, 0.0, 0.0);
        dest_door.end = Vector3::new(3.0, 3.0, 0.0);
        app.tabs[i]
            .scene
            .define_block_from_owned_entities(
                vec![EntityType::Line(dest_door)],
                "Door",
                glam::DVec3::ZERO,
            )
            .unwrap();

        let name = app
            .import_document_as_block(doc, "Imported".to_string())
            .unwrap();
        assert_eq!(name, "Imported");

        let doc = &app.tabs[i].scene.session.document;
        // Both definitions survive: the destination's original and the imported one.
        assert!(
            doc.block_records.get("Door").is_some(),
            "destination's own Door must be preserved"
        );
        assert!(
            doc.block_records.get("Door (2)").is_some(),
            "imported nested Door must be renamed to Door (2)"
        );
        // The imported Fixture's nested INSERT must point at the imported Door (2),
        // not silently resolve to the destination's unrelated Door.
        assert_eq!(
            nested_insert_target(doc, "Fixture"),
            Some("Door (2)".to_string()),
            "Fixture must reference the renamed imported Door, not the destination's"
        );
        assert_eq!(
            nested_insert_target(doc, "Door (2)"),
            None,
            "imported Door (2) has no nested INSERTs"
        );
    }

    /// #6308: a drawing named after the dynamic block it holds one reference
    /// to gives that block, states included, again and again.
    #[test]
    fn a_drawing_of_one_reference_to_its_own_block_gives_that_block() {
        let mut source = fresh();
        let i = source.active_tab;
        let scene = &mut source.tabs[i].scene;
        let lines = [1.0, 2.0].map(|x| {
            EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(x, 0.0, 0.0)))
        });
        scene.define_block_from_owned_entities(lines.into(), "bed", glam::DVec3::ZERO).unwrap();
        let definition = scene.session.document.block_records.get("bed").unwrap().handle;
        crate::scene::block_visibility::create(&mut scene.session.document, definition, Vector3::ZERO)
            .unwrap();
        let insert = document::entities::Insert::new("bed".to_string(), Vector3::new(76.0, 188.0, 0.0));
        let insert = scene.add_entity(EntityType::Insert(Box::new(insert)));
        scene.visibility_representation(insert).expect("the reference shows its own copy");
        let file = scene.session.document.clone();

        let mut app = fresh();
        let i = app.active_tab;
        for (file_name, name) in [("bed", "bed"), ("bed", "bed (2)"), ("abc", "abc")] {
            assert_eq!(app.import_document_as_block(file.clone(), file_name.into()).unwrap(), name);
            let doc = &app.tabs[i].scene.session.document;
            let record = doc.block_records.get(name).unwrap().handle;
            assert!(crate::scene::block_visibility::parameter(doc, record).is_some(), "{name}");
            assert_eq!(crate::scene::block_authoring::members(doc, record).len(), 2, "{name}");
        }
    }

    /// #6308: a drawing named like a block nested in it comes in, the nested
    /// block under another name.
    #[test]
    fn a_drawing_named_like_its_nested_block_keeps_both() {
        let mut app = fresh();
        let doc = nested_foreign_doc(&app);
        assert_eq!(app.import_document_as_block(doc, "fixture".into()).unwrap(), "fixture");
        let doc = &app.tabs[app.active_tab].scene.session.document;
        assert_eq!(nested_insert_target(doc, "fixture"), Some("Fixture (2)".to_string()));
        assert_eq!(nested_insert_target(doc, "Fixture (2)"), Some("Door".to_string()));
    }

    #[test]
    fn blockpalette_refresh_lists_and_places_block() {
        let mut app = fresh();
        let doc = foreign_doc(&app);
        let name = app
            .import_document_as_block(doc, "Fixture".to_string())
            .unwrap();
        app.refresh_block_palette();
        assert!(app.block_dialogs.block_palette.blocks.iter().any(|b| b.name == "Fixture"));
        app.start_block_placement(&name);
        let cmd = app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .expect("INSERT running");
        assert_eq!(cmd.name(), "-INSERT");
        assert_eq!(app.block_dialogs.block_palette.placing.as_deref(), Some("Fixture"));
    }

    #[test]
    fn blockpalette_reflects_new_block_without_reopen() {
        use document::types::Transform;

        let mut app = fresh();
        let i = app.active_tab;

        // Reproduce the user-facing flow: select entities and run the BLOCK
        // command, which goes through `create_block_from_entities` (not the
        // clipboard / paste-as-block path).
        let mut line = Line::new();
        line.start = Vector3::ZERO;
        line.end = Vector3::new(10.0, 0.0, 0.0);
        let first = app.tabs[i].scene.add_entity(EntityType::Line(line));
        app.tabs[i].scene.select_entity(first, false);
        app.panels_shown.show_block_palette = true;
        let ws = Transform::identity();
        let id = Transform::identity();
        app.tabs[i]
            .scene
            .create_block_from_entities(&[first], "First", &ws, &id)
            .unwrap();
        app.refresh_block_palette_if_stale();
        assert!(app.block_dialogs.block_palette.blocks.iter().any(|b| b.name == "First"));

        // Create a second block on the same tab, then re-run the per-update
        // stale check. It must pick up the new block WITHOUT reopening.
        line = Line::new();
        line.start = Vector3::ZERO;
        line.end = Vector3::new(9.0, 0.0, 0.0);
        let second = app.tabs[i].scene.add_entity(EntityType::Line(line));
        app.tabs[i].scene.select_entity(second, false);
        app.tabs[i]
            .scene
            .create_block_from_entities(&[second], "Second", &ws, &id)
            .unwrap();
        app.refresh_block_palette_if_stale();
        assert!(
            app.block_dialogs.block_palette.blocks.iter().any(|b| b.name == "Second"),
            "Second must appear without reopening the panel"
        );
    }

    #[test]
    fn block_name_from_file_avoids_collisions() {
        let mut app = fresh();
        let i = app.active_tab;
        let mut line = Line::new();
        line.start = Vector3::ZERO;
        line.end = Vector3::new(1.0, 0.0, 0.0);
        app.tabs[i]
            .scene
            .define_block_from_owned_entities(
                vec![EntityType::Line(line)],
                "Chair",
                glam::DVec3::ZERO,
            )
            .unwrap();
        assert_eq!(app.block_name_from_file("Chair"), "Chair (2)");
        assert_eq!(app.block_name_from_file("Table"), "Table");
    }

    #[test]
    fn save_as_rebases_live_doc_paths() {
        // F4: on Save-As completion the live document's relative reference
        // paths are rebased onto the new base dir (same helper the save
        // snapshot used), so the session agrees with the file just written.
        let mut app = fresh();
        let i = app.active_tab;
        let dir = std::env::temp_dir().join(format!(
            "ocs_saveas_rebase_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old_dir = dir.join("old");
        let new_dir = dir.join("new");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();
        let mut br = document::tables::BlockRecord::new("PLAN");
        br.flags.is_xref = true;
        br.xref_path = "refs/plan.dwg".to_string();
        br.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(br).unwrap();
        app.tabs[i].current_path = Some(old_dir.join("host.dwg"));
        let tab_id = app.tabs[i].id;
        let job_id = 4242u64;
        app.file_jobs.active_save_jobs.insert(tab_id, job_id);
        let outcome = crate::app::SaveOutcome {
            job_id,
            tab_id,
            epoch: app.tabs[i].scene.epochs.geometry_epoch,
            revision: app.tabs[i].edit_revision,
            camera_generation: app.tabs[i].scene.epochs.camera_generation,
            path: new_dir.join("host.dwg"),
            physical_path: None,
            version: app.tabs[i].scene.session.document.version,
            previous_autosave: None,
            set_current_path: true,
            purpose: crate::app::SavePurpose::SaveAs,
            continuation: crate::app::SaveContinuation::None,
            refreshed_preview: None,
            own_folders: Default::default(),
            gradings_as_blocks: 0,
            result: Ok(()),
        };
        let _ = app.on_save_finished(outcome);
        assert_eq!(
            app.tabs[i].current_path.as_deref(),
            Some(new_dir.join("host.dwg").as_path())
        );
        let br = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap();
        assert_eq!(br.xref_path, "../old/refs/plan.dwg");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn palette_tmpdir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ocs_palette_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn palette_output(app: &OpenCADStudio, start: usize) -> String {
        app.command_line.history[start..]
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn draworder_from_xref_row_moves_both_placements_and_undo_restores_them() {
        use crate::app::Message;
        use crate::ui::window::xref_manager::XrefRowId;
        use document::{entities::Insert, tables::BlockRecord};

        let mut app = fresh();
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let mut ortho = BlockRecord::new("ORTHO");
        ortho.flags.is_xref = true;
        ortho.xref_path = "maps/ortho.dwg".into();
        ortho.handle = scene.session.document.allocate_handle();
        scene.session.document.block_records.add(ortho).unwrap();
        let placement = || EntityType::Insert(Box::new(Insert::new("ORTHO", Vector3::ZERO)));
        let first = scene.add_entity_clone(placement());
        let line = scene.add_entity_clone(EntityType::Line(Line::new()));
        let second = scene.add_entity_clone(placement());
        let mut locked = document::tables::Layer::new("Locked");
        locked.handle = scene.session.document.allocate_handle();
        locked.flags.locked = true;
        let mut insert = placement();
        insert.common_mut().layer = "Locked".into();
        insert.common_mut().layer_handle = Some(locked.handle);
        scene.session.document.layers.add(locked).unwrap();
        let fixed = scene.add_entity_clone(insert);
        app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_draworder_host.dwg"));
        app.refresh_xref_manager();
        let entry = app
            .xref_ui
            .xref_manager
            .entries
            .iter()
            .find(|e| e.name == "ORTHO")
            .unwrap();
        let id = XrefRowId::of(entry.key, &entry.saved_path);
        let order = |app: &OpenCADStudio| {
            let depths = app.tabs[i].scene.draw_depth_map();
            let mut placed = [first, line, second, fixed];
            placed.sort_by(|a, b| depths[&a.value()][0].total_cmp(&depths[&b.value()][0]));
            placed
        };
        assert_eq!(order(&app), [first, line, second, fixed]);
        let stale = XrefRowId::of(0, "missing.dwg");
        let _ = app.update(Message::Xref(XrefMsg::RowDrawOrder(stale, false)));
        assert_eq!(order(&app), [first, line, second, fixed]);
        let _ = app.update(Message::Xref(XrefMsg::RowDrawOrder(id.clone(), false)));
        assert_eq!(order(&app), [first, second, line, fixed]);
        let _ = app.update(Message::Xref(XrefMsg::RowDrawOrder(id.clone(), true)));
        assert_eq!(order(&app), [line, fixed, first, second]);
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert_eq!(order(&app), [first, second, line, fixed]);

        // A paper-space command must not reach the model's placements.
        let scene = &mut app.tabs[i].scene;
        scene.session.document.add_layout("Sheet").unwrap();
        scene.set_current_layout("Sheet".into());
        app.refresh_xref_manager();
        let before = app.tabs[i].history.undo_stack.len();
        let _ = app.update(Message::Xref(XrefMsg::RowDrawOrder(id, true)));
        assert_eq!(app.tabs[i].history.undo_stack.len(), before);
    }

    #[test]
    fn xref_rowop_unknown_id_is_noop() {
        // #49 RED: row messages carry (key, saved_path) identity and resolve
        // at dispatch; a deleted row's id must no-op instead of hitting whatever
        // row now sits at the old index. Fails to compile until the payload
        // carries XrefRowId instead of usize.
        use crate::app::Message;
        use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
        let mut app = fresh();
        let i = app.active_tab;
        let start = app.command_line.history.len();
        let ghost = XrefRowId {
            key: u64::MAX,
            saved_path: "gone.dwg".to_string(),
        };
        let records_before = app.tabs[i].scene.session.document.block_records.iter().count();
        let _ = app.update(Message::Xref(XrefMsg::RowOp(ghost, XrefPaletteOp::Detach)));
        assert_eq!(
            app.tabs[i].scene.session.document.block_records.iter().count(),
            records_before,
            "no-op must not disturb the document"
        );
        let out = palette_output(&app, start);
        assert!(
            !out.contains("detached"),
            "unknown id must not detach anything, got: {out:?}"
        );
    }

    #[test]
    fn palette_rowop_nested_reports_per_entry() {
        // Behavioral matrix: every row op on a NESTED row via the GUI
        // message path. Nested rows must report per-entry errors (CLI
        // wording), never silently skip.
        use crate::app::Message;
        use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
        use document::tables::BlockRecord;
        let dir = palette_tmpdir("nestedmatrix");
        let mut host_doc = document::Document::new();
        let mut inner = BlockRecord::new("INNER");
        inner.flags.is_xref = true;
        inner.xref_path = "inner.dwg".to_string();
        host_doc.block_records.add(inner).unwrap();
        let bytes = crate::io::save_to_bytes(&host_doc, "dwg", host_doc.version).unwrap();
        std::fs::write(dir.join("host.dwg"), &bytes).unwrap();
        let mut app = fresh();
        let i = app.active_tab;
        let mut br = BlockRecord::new("HOST");
        br.flags.is_xref = true;
        br.xref_path = dir.join("host.dwg").to_string_lossy().into_owned();
        br.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(br).unwrap();
        app.tabs[i].current_path = Some(dir.join("app.dwg"));
        app.refresh_xref_manager();
        let row = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .find(|e| e.name == "INNER")
            .expect("nested INNER listed");
        assert!(row.parent_key.is_some());
        let row_id = XrefRowId::of(row.key, &row.saved_path);
        for op in [
            XrefPaletteOp::Detach,
            XrefPaletteOp::Unload,
            XrefPaletteOp::Reload,
            XrefPaletteOp::Bind,
            XrefPaletteOp::Overlay,
        ] {
            let start = app.command_line.history.len();
            let _ = app.update(Message::Xref(XrefMsg::RowOp(row_id.clone(), op)));
            let out = palette_output(&app, start);
            assert!(
                out.contains("INNER"),
                "op {op:?} on nested row gave: {out:?}"
            );
            assert!(
                app.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .get("HOST")
                    .is_some(),
                "op {op:?} must not mutate the direct reference"
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn xref_palette_rename_handles_cancel_commit_filter_and_undo() {
        use crate::ui::window::xref_manager::XrefRowId;
        let mut app = fresh();
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let mut record = document::tables::BlockRecord::new("PLAN");
        record.handle = doc.allocate_handle();
        record.xref_path = "maps/plan.dwg".into();
        record.flags.is_xref = true;
        let id = XrefRowId::of(record.handle.value(), &record.xref_path);
        doc.block_records.add(record).unwrap();
        let insert = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new("PLAN", Vector3::ZERO))))
            .unwrap();
        app.refresh_xref_manager();
        let send = |app: &mut OpenCADStudio, msg| {
            let _ = app.update(Message::Xref(msg));
        };
        let name = |app: &OpenCADStudio| {
            let name = &app.xref_ui.xref_manager.entries[0].name;
            let doc = &app.tabs[i].scene.session.document;
            assert!(matches!(doc.get_entity(insert), Some(EntityType::Insert(ins)) if &ins.block_name == name));
            assert_eq!(doc.block_records.get(name).unwrap().handle.value(), id.key);
            name.clone()
        };
        send(&mut app, XrefMsg::RenameStart(id.clone()));
        send(&mut app, XrefMsg::RenameInput("discard".into()));
        send(&mut app, XrefMsg::RenameCancel);
        assert!(app.xref_ui.xref_manager.rename.is_none());
        assert_eq!(name(&app), "PLAN");
        send(&mut app, XrefMsg::RenameStart(id.clone()));
        send(&mut app, XrefMsg::RenameInput("bad|name".into()));
        send(&mut app, XrefMsg::RenameApply(id.clone()));
        assert!(app.xref_ui.xref_manager.rename.is_some());
        assert_eq!(name(&app), "PLAN");
        send(&mut app, XrefMsg::RenameInput("Mapa Łodzi".into()));
        send(&mut app, XrefMsg::RenameApply(id.clone()));
        assert_eq!(name(&app), "Mapa Łodzi");
        assert_eq!(app.tabs[i].xref_report[0].0, "Mapa Łodzi");
        assert_eq!(app.xref_ui.xref_manager.entries[0].saved_path, id.saved_path);
        send(&mut app, XrefMsg::FilterChanged("łodzi".into()));
        assert_eq!(app.xref_ui.xref_manager.display_rows().len(), 2);
        send(&mut app, XrefMsg::FilterChanged(String::new()));
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert_eq!(app.tabs[i].xref_report[0].0, "PLAN");
        app.refresh_xref_manager();
        assert_eq!(name(&app), "PLAN");
        let _ = app.update(Message::History(HistoryMsg::Redo));
        assert_eq!(app.tabs[i].xref_report[0].0, "Mapa Łodzi");
        app.refresh_xref_manager();
        assert_eq!(name(&app), "Mapa Łodzi");
    }

    #[test]
    fn palette_detach_unload_rowop_gui_path() {
        // Reproduction for "Detach/Unload from the palette do nothing":
        // drive the exact GUI message path (row right-click menu item).
        use crate::app::Message;
        use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
        use document::tables::BlockRecord;
        let mut app = fresh();
        let i = app.active_tab;
        for name in ["PLAN", "SITE"] {
            let mut br = BlockRecord::new(name);
            br.flags.is_xref = true;
            br.xref_path = format!("old/{}.dwg", name.to_lowercase());
            br.handle = app.tabs[i].scene.session.document.allocate_handle();
            app.tabs[i].scene.session.document.block_records.add(br).unwrap();
        }
        app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_repro_host.dwg"));
        app.refresh_xref_manager();
        let plan = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .find(|e| e.name == "PLAN")
            .expect("PLAN listed")
            .clone();
        let plan_id = XrefRowId::of(plan.key, &plan.saved_path);
        let start = app.command_line.history.len();
        let _ = app.update(Message::Xref(XrefMsg::RowOp(plan_id, XrefPaletteOp::Detach)));
        let out = palette_output(&app, start);
        assert!(out.contains("PLAN"), "detach output missing, got: {out:?}");
        assert!(
            app.tabs[i]
                .scene
                .session.document
                .block_records
                .get("PLAN")
                .is_none(),
            "PLAN definition must be gone"
        );
        let site = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .find(|e| e.name == "SITE")
            .expect("SITE listed")
            .clone();
        let site_id = XrefRowId::of(site.key, &site.saved_path);
        let start = app.command_line.history.len();
        let _ = app.update(Message::Xref(XrefMsg::RowOp(site_id, XrefPaletteOp::Unload)));
        let out = palette_output(&app, start);
        assert!(out.contains("SITE"), "unload output missing, got: {out:?}");
        assert_eq!(
            app.xref_ui.xref_manager
                .entries
                .iter()
                .find(|e| e.name == "SITE")
                .unwrap()
                .status,
            crate::io::xref_model::RefStatus::Unloaded
        );
    }

    /// Removing a reference without the right-click menu: after a click in
    /// the list, Delete detaches the selected references (one undo step) and
    /// leaves the drawing's own selection alone; a click in the drawing gives
    /// Delete back to the drawing. The toolbar's Detach is greyed until a
    /// reference is selected.
    #[test]
    fn delete_in_the_reference_list_detaches_the_selected_references() {
        use crate::app::Message;
        use crate::ui::window::xref_manager::XrefRowId;
        use document::tables::BlockRecord;
        let mut app = fresh();
        let i = app.active_tab;
        for name in ["PLAN", "SITE"] {
            let mut br = BlockRecord::new(name);
            br.flags.is_xref = true;
            br.xref_path = format!("old/{}.dwg", name.to_lowercase());
            br.handle = app.tabs[i].scene.session.document.allocate_handle();
            app.tabs[i].scene.session.document.block_records.add(br).unwrap();
        }
        app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_repro_host.dwg"));
        app.panels_shown.show_external_references = true;
        app.refresh_xref_manager();
        let row = |app: &OpenCADStudio, name: &str| {
            let e = app
                .xref_ui.xref_manager
                .entries
                .iter()
                .find(|e| e.name == name)
                .unwrap_or_else(|| panic!("{name} listed"));
            XrefRowId::of(e.key, &e.saved_path)
        };
        let has = |app: &OpenCADStudio, name: &str| {
            app.tabs[i].scene.session.document.block_records.get(name).is_some()
        };
        assert!(app.xref_ui.xref_manager.detach_gate().is_some(), "nothing selected");

        // Delete without a click in the list stays the drawing's.
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("DELETE".into())));
        assert!(has(&app, "PLAN") && has(&app, "SITE"));

        let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(row(&app, "PLAN"))));
        assert!(app.xref_ui.xref_manager.keys_active);
        assert!(app.xref_ui.xref_manager.detach_gate().is_none());
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("DELETE".into())));
        assert!(!has(&app, "PLAN"), "Delete detached PLAN");
        assert!(has(&app, "SITE"), "SITE was not selected");

        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert!(has(&app, "PLAN"), "one undo step brings it back");

        // A click in the drawing gives Delete back to the drawing.
        let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(row(&app, "SITE"))));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        assert!(!app.xref_ui.xref_manager.keys_active);
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("DELETE".into())));
        assert!(has(&app, "SITE"));

        // Esc in the list gives the keys back as well.
        let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(row(&app, "SITE"))));
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
        assert!(!app.xref_ui.xref_manager.keys_active);
    }

    #[test]
    fn palette_overlay_and_pathtype_rowop_gui_path() {
        // Row-menu Overlay + Change-Path row ops on a direct row via the
        // GUI message path: type flag flips, saved path clears.
        use crate::app::Message;
        use crate::io::xref_model::{Pathtype, RefType};
        use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
        use document::tables::BlockRecord;
        let mut app = fresh();
        let i = app.active_tab;
        let mut br = BlockRecord::new("PLAN");
        br.flags.is_xref = true;
        br.xref_path = "old/plan.dwg".to_string();
        br.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(br).unwrap();
        app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_rowop_host.dwg"));
        app.refresh_xref_manager();
        let plan = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .find(|e| e.name == "PLAN")
            .expect("PLAN listed")
            .clone();
        let plan_id = XrefRowId::of(plan.key, &plan.saved_path);
        let start = app.command_line.history.len();
        let _ = app.update(Message::Xref(XrefMsg::RowOp(plan_id.clone(), XrefPaletteOp::Overlay)));
        let out = palette_output(&app, start);
        assert!(out.contains("PLAN"), "got: {out:?}");
        let br = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap();
        assert!(br.flags.is_xref_overlay && !br.flags.is_xref);
        assert_eq!(
            app.xref_ui.xref_manager
                .entries
                .iter()
                .find(|e| e.name == "PLAN")
                .unwrap()
                .ref_type,
            RefType::Overlay
        );
        let _ = app.update(Message::Xref(XrefMsg::ToggleRowType(plan_id.clone())));
        let current = &app.tabs[i]
            .scene
            .session
            .document
            .block_records
            .get("PLAN")
            .unwrap()
            .flags;
        assert!(current.is_xref && !current.is_xref_overlay);
        let _ = app.update(Message::Xref(XrefMsg::ToggleRowType(plan_id.clone())));
        assert!(
            app.tabs[i]
                .scene
                .session
                .document
                .block_records
                .get("PLAN")
                .unwrap()
                .flags
                .is_xref_overlay
        );
        let start = app.command_line.history.len();
        let _ = app.update(Message::Xref(XrefMsg::RowOp(
            plan_id,
            XrefPaletteOp::Pathtype(Pathtype::None),
        )));
        let out = palette_output(&app, start);
        assert!(out.contains("PLAN"), "got: {out:?}");
        let br = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap();
        assert_eq!(
            br.xref_path, "plan.dwg",
            "Remove Path strips to the bare filename"
        );
    }

    #[test]
    fn palette_reload_all_resolves_direct_refs() {
        // Toolbar Reload All against a real on-disk reference: full
        // resolve, per-ref report, entry back to Loaded.
        use document::tables::BlockRecord;
        let dir = palette_tmpdir("reloadall");
        let ref_doc = document::Document::new();
        let bytes = crate::io::save_to_bytes(&ref_doc, "dwg", ref_doc.version).unwrap();
        std::fs::write(dir.join("plan.dwg"), &bytes).unwrap();
        let mut app = fresh();
        let i = app.active_tab;
        let mut br = BlockRecord::new("PLAN");
        br.flags.is_xref = true;
        br.xref_path = dir.join("plan.dwg").to_string_lossy().into_owned();
        br.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(br).unwrap();
        app.tabs[i].current_path = Some(dir.join("host.dwg"));
        let start = app.command_line.history.len();
        app.xref_manager_reload_all();
        let out = palette_output(&app, start);
        assert!(
            out.contains("PLAN"),
            "reload-all must report the reference, got: {out:?}"
        );
        let entry = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .find(|e| e.name == "PLAN")
            .expect("PLAN listed");
        assert_eq!(
            entry.status,
            crate::io::xref_model::RefStatus::Loaded,
            "PLAN must resolve Loaded"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A PDF underlay whose file changed is read again by Reload on its row,
    /// by Reload All and by the commands, and is no longer stale (#6405).
    #[test]
    fn a_changed_underlay_file_is_read_again() {
        use crate::io::xref_model::RefStatus;
        use crate::scene::model::pdf_raster;
        use crate::ui::window::xref_manager::XrefPaletteOp;
        use document::objects::{ObjectType, UnderlayDefinition};
        let page = |width: u32| {
            let mut bytes = b"%PDF-1.7\n".to_vec();
            let mut offsets = Vec::new();
            for (n, object) in [
                "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
                "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
                format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} 72] >>"),
            ]
            .iter()
            .enumerate()
            {
                offsets.push(bytes.len());
                bytes.extend(format!("{} 0 obj\n{object}\nendobj\n", n + 1).as_bytes());
            }
            let xref = bytes.len();
            bytes.extend(b"xref\n0 4\n0000000000 65535 f \n");
            for offset in offsets {
                bytes.extend(format!("{offset:010} 00000 n \n").as_bytes());
            }
            bytes.extend(format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
            bytes
        };
        let dir = palette_tmpdir("pdfreload");
        let file = dir.join("sheet.pdf");
        let written = |width: u32, age: u64| {
            std::fs::write(&file, page(width)).unwrap();
            let when = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options().write(true).open(&file).unwrap().set_modified(when).unwrap();
        };
        for relative in [false, true] {
            written(72, 900);
            let stored = if relative { "sheet.pdf".to_string() } else { file.to_string_lossy().into_owned() };
            let mut app = fresh();
            let i = app.active_tab;
            app.tabs[i].current_path = Some(dir.join("host.dwg"));
            let document = &mut app.tabs[i].scene.session.document;
            let key = document.allocate_handle();
            let mut definition = UnderlayDefinition::pdf(&stored, "1");
            definition.handle = key;
            document.objects.insert(key, ObjectType::UnderlayDefinition(definition));
            let mut underlay = document::entities::Underlay::pdf();
            underlay.definition_handle = key;
            document.add_entity(EntityType::Underlay(Box::new(underlay))).unwrap();
            // The attach window keeps the bytes it read.
            pdf_raster::register_source(&stored, std::sync::Arc::new(page(72)));
            app.refresh_xref_manager();
            let width = || (pdf_raster::page_size_inches(&stored, "1").unwrap().0 * 72.0).round() as u32;
            let status = |app: &mut OpenCADStudio| {
                app.refresh_xref_manager();
                app.xref_ui.xref_manager.entries.iter().find(|e| e.key == key.value()).unwrap().status
            };
            for (step, way) in ["row", "all", "XRELOAD", "XREF Reload sheet*"].into_iter().enumerate() {
                let new = 144 + 72 * step as u32;
                written(new, 600 - 100 * step as u64);
                assert_eq!(status(&mut app), RefStatus::Stale, "{way} {relative}");
                match way {
                    "row" => {
                        let row = app.xref_ui.xref_manager.entries.iter().position(|e| e.key == key.value()).unwrap();
                        app.xref_ui.xref_manager.selected.insert(row);
                        app.xref_manager_op(XrefPaletteOp::Reload);
                    }
                    "all" => drop(app.update(crate::app::Message::Xref(XrefMsg::ManagerReloadAll))),
                    command => drop(app.run_command_line(command)),
                }
                assert_eq!(width(), new, "{way} {relative}");
                assert_eq!(status(&mut app), RefStatus::Loaded, "{way} {relative}");
            }
            // A file that is gone keeps what was read.
            std::fs::remove_file(&file).unwrap();
            let kept = pdf_raster::registered_source_bytes(&stored).is_some();
            let _ = app.run_command_line("XRELOAD");
            assert_eq!(pdf_raster::registered_source_bytes(&stored).is_some(), kept);
            assert_eq!(status(&mut app), RefStatus::NotFound);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_replace_prompt_prefills_command_line() {
        // Toolbar Find and Replace hands the existing `XREF Path Find`
        // parsing a prefilled command line.
        use crate::app::Message;
        let mut app = fresh();
        let _ = app.update(Message::Xref(XrefMsg::FindReplacePrompt));
        assert_eq!(app.command_line.input, "XREF Path Find ");
    }

    #[test]
    fn palette_unload_nested_reports_per_entry() {
        // F6: palette Unload on a nested row reports the per-entry nested
        // error (CLI wording) instead of the confusing 'no loaded reference'.
        use crate::ui::window::xref_manager::XrefPaletteOp;
        use document::tables::BlockRecord;
        let dir = palette_tmpdir("nested");
        let mut host_doc = document::Document::new();
        let mut inner = BlockRecord::new("INNER");
        inner.flags.is_xref = true;
        inner.xref_path = "inner.dwg".to_string();
        host_doc.block_records.add(inner).unwrap();
        let bytes = crate::io::save_to_bytes(&host_doc, "dwg", host_doc.version).unwrap();
        std::fs::write(dir.join("host.dwg"), &bytes).unwrap();
        let mut app = fresh();
        let i = app.active_tab;
        let mut br = BlockRecord::new("HOST");
        br.flags.is_xref = true;
        br.xref_path = dir.join("host.dwg").to_string_lossy().into_owned();
        br.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(br).unwrap();
        app.tabs[i].current_path = Some(dir.join("app.dwg"));
        app.refresh_xref_manager();
        let idx = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .position(|e| e.name == "INNER")
            .expect("nested INNER listed");
        assert!(app.xref_ui.xref_manager.entries[idx].parent_key.is_some());
        app.xref_ui.xref_manager.selected.insert(idx);
        let start = app.command_line.history.len();
        app.xref_manager_op(XrefPaletteOp::Unload);
        let out = palette_output(&app, start);
        assert!(out.contains("INNER"), "got: {out:?}");
        assert_eq!(app.command_line.history.len(), start + 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn palette_reload_loads_unloaded_image() {
        // Palette Reload on an unloaded image row loads it again (#3368).
        use crate::io::xref_model::RefKind;
        use crate::ui::window::xref_manager::XrefPaletteOp;
        use document::objects::{ImageDefinition, ObjectType};
        let dir = palette_tmpdir("imgreload");
        let mut app = fresh();
        let i = app.active_tab;
        let h = app.tabs[i].scene.session.document.allocate_handle();
        let mut def = ImageDefinition::with_dimensions("img.png", 8, 8);
        def.handle = h;
        app.tabs[i]
            .scene
            .session.document
            .objects
            .insert(h, ObjectType::ImageDefinition(def));
        let mut img = document::entities::RasterImage::new(
            "img.png",
            document::types::Vector3::ZERO,
            8.0,
            8.0,
        );
        img.definition_handle = Some(h);
        app.tabs[i]
            .scene
            .session.document
            .add_entity(document::EntityType::RasterImage(Box::new(img)))
            .unwrap();
        app.tabs[i].current_path = Some(dir.join("host.dwg"));
        app.refresh_xref_manager();
        let idx = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .position(|e| e.kind == RefKind::Image)
            .expect("image listed");
        let key = app.xref_ui.xref_manager.entries[idx].key;
        app.xref_ui.xref_manager.selected.insert(idx);
        app.tabs[i].xref_unloaded.add(key);
        let start = app.command_line.history.len();
        app.xref_manager_op(XrefPaletteOp::Reload);
        let out = palette_output(&app, start);
        assert!(!out.contains("drawing references only"), "got: {out:?}");
        assert!(
            !app.tabs[i].xref_unloaded.is_unloaded(key),
            "image must be loaded again"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn interactive_dialog_action_pick_updates_table() {
        use crate::command::{CadCommand, CmdResult};
        use ocs_plugin_api::dialog::{
            DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue,
        };
        use std::collections::HashMap;

        struct MockStartupCommand {
            scripts: Vec<String>,
        }

        impl CadCommand for MockStartupCommand {
            fn name(&self) -> &'static str {
                "MOCKSTARTUP"
            }
            fn prompt(&self) -> String {
                "Mock startup prompt".to_string()
            }
            fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
                CmdResult::Cancel
            }
            fn on_enter(&mut self) -> CmdResult {
                CmdResult::Cancel
            }

            fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
                Some(self)
            }

            fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
                Some(self)
            }
        }

        impl crate::command::DialogCommand for MockStartupCommand {
            fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
                if event.control_id == "file_input" && event.action == "pick" {
                    if let Some(DialogValue::FilePath(p)) = event.value {
                        self.scripts.push(p);
                        let mut updates = HashMap::new();
                        updates.insert(
                            "scripts_table".to_string(),
                            DialogValue::Table(
                                self.scripts.iter().map(|s| vec![s.clone()]).collect(),
                            ),
                        );
                        updates.insert(
                            "file_input".to_string(),
                            DialogValue::FilePath(String::new()),
                        );
                        return DialogActionResponse::UpdateValues(updates);
                    }
                }
                DialogActionResponse::None
            }
        }

        let mut app = fresh();
        let i = app.active_tab;
        app.tabs[i].active_cmd = Some(Box::new(MockStartupCommand {
            scripts: Vec::new(),
        }));

        let def = DialogDef::new("Startup Test")
            .with_control(DialogControl::FilePicker {
                id: "file_input".to_string(),
                label: "Select Script:".to_string(),
                default_path: String::new(),
                filter_name: "LISP".to_string(),
                extensions: vec!["lsp".to_string()],
                save: false,
            })
            .with_control(DialogControl::Table {
                id: "scripts_table".to_string(),
                label: Some("Startup Scripts".to_string()),
                headers: vec!["Path".to_string()],
                rows: vec![],
                allow_add: true,
                allow_delete: true,
            });

        app.open_plugin_dialog(def);

        let initial_table = app
            .plugins.plugin_dialog_state
            .as_ref()
            .unwrap()
            .table_values
            .get("scripts_table")
            .unwrap();
        assert_eq!(initial_table.len(), 0);

        // Simulate typing into the file input (should send "change", not "pick")
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::FileTextChange(
            "file_input".to_string(),
            "C:/AutoLISP/partial".to_string(),
        )));
        {
            let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
            assert_eq!(state.table_values.get("scripts_table").unwrap().len(), 0);
            assert_eq!(
                state.file_values.get("file_input").unwrap(),
                "C:/AutoLISP/partial"
            );
        }

        // Simulate picking a file via Browse dialog (sends "pick")
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::FilePicked(
            "file_input".to_string(),
            Some(std::path::PathBuf::from("C:/AutoLISP/my_startup.lsp")),
        )));

        let updated_state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        let updated_table = updated_state.table_values.get("scripts_table").unwrap();
        assert_eq!(updated_table.len(), 1);
        assert_eq!(updated_table[0][0], "C:/AutoLISP/my_startup.lsp");
        assert_eq!(updated_state.file_values.get("file_input").unwrap(), "");
    }

    #[test]
    fn interactive_dialog_choice_static_and_dynamic_text_and_tab_routing() {
        use crate::command::{CadCommand, CmdResult};
        use ocs_plugin_api::dialog::{
            DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue,
        };
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};

        let recorded_events: Arc<Mutex<Vec<DialogEvent>>> = Arc::new(Mutex::new(Vec::new()));

        struct ChoiceRecorderCmd {
            events: Arc<Mutex<Vec<DialogEvent>>>,
            pending_updates: Vec<(String, HashMap<String, DialogValue>)>,
        }

        impl CadCommand for ChoiceRecorderCmd {
            fn name(&self) -> &'static str {
                "CHOICERECORDER"
            }
            fn prompt(&self) -> String {
                "Choice recorder".to_string()
            }
            fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
                CmdResult::Cancel
            }
            fn on_enter(&mut self) -> CmdResult {
                CmdResult::Cancel
            }

            fn plugin_command(&self) -> Option<&dyn crate::command::PluginCommand> {
                Some(self)
            }

            fn plugin_command_mut(&mut self) -> Option<&mut dyn crate::command::PluginCommand> {
                Some(self)
            }

            fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
                Some(self)
            }

            fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
                Some(self)
            }
        }

        impl crate::command::DialogCommand for ChoiceRecorderCmd {
            fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
                self.events.lock().unwrap().push(event.clone());
                if event.control_id == "mode" && event.action == "change" {
                    let mut updates = HashMap::new();
                    updates.insert(
                        "submode".to_string(),
                        DialogValue::ChoiceOptions {
                            options: vec!["Dyn X".to_string(), "Dyn Y".to_string()],
                            selected_index: 1,
                        },
                    );
                    self.pending_updates
                        .push(("Choice Test".to_string(), updates));
                }
                DialogActionResponse::None
            }
        }

        impl crate::command::PluginCommand for ChoiceRecorderCmd {
            fn take_pending_panel_updates(
                &mut self,
            ) -> Vec<(String, HashMap<String, DialogValue>)> {
                std::mem::take(&mut self.pending_updates)
            }
        }

        let mut app = fresh();
        let _ = app.update(Message::Tab(TabMsg::New));
        let second_tab = app.active_tab;
        let opening_tab = 0;
        assert_ne!(opening_tab, second_tab);
        app.active_tab = opening_tab;
        app.tabs[opening_tab].active_cmd = Some(Box::new(ChoiceRecorderCmd {
            events: recorded_events.clone(),
            pending_updates: Vec::new(),
        }));

        let def = DialogDef::new("Choice Test")
            .with_control(DialogControl::Choice {
                id: "mode".to_string(),
                label: "Mode".to_string(),
                options: vec!["Static Alpha".to_string(), "Static Beta".to_string()],
                default_index: 0,
            })
            .with_control(DialogControl::Choice {
                id: "submode".to_string(),
                label: "Submode".to_string(),
                options: vec!["Init 1".to_string()],
                default_index: 0,
            });

        app.open_plugin_dialog_on_tab(opening_tab, def, None);

        // Switch active_tab to the other tab to verify events still route to opening_tab
        app.active_tab = second_tab;
        assert_ne!(app.active_tab, opening_tab);

        // Select static option index 1 ("Static Beta")
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ChoiceSelect("mode".to_string(), 1)));

        {
            let events = recorded_events.lock().unwrap();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].control_id, "mode");
            assert_eq!(events[0].action, "change");
            assert_eq!(
                events[0].value,
                Some(DialogValue::Choice {
                    index: 1,
                    text: "Static Beta".to_string(),
                })
            );
        }

        // Verify pending panel updates updated the open dialog's "submode" options
        {
            let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
            assert_eq!(state.choice_option_text("submode", 1), "Dyn Y");
            assert_eq!(state.choice_values.get("submode").copied(), Some(1));
        }

        // Select dynamic option index 0 ("Dyn X")
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ChoiceSelect("submode".to_string(), 0)));
        {
            let events = recorded_events.lock().unwrap();
            assert_eq!(events.len(), 2);
            assert_eq!(
                events[1].value,
                Some(DialogValue::Choice {
                    index: 0,
                    text: "Dyn X".to_string(),
                })
            );
        }
    }

    #[test]
    fn interactive_dialog_button_fallback_when_command_returns_none() {
        use ocs_plugin_api::dialog::{DialogControl, DialogDef};

        let mut app = fresh();
        let def = DialogDef::new("Button Fallback Test")
            .with_control(DialogControl::Text {
                id: "txt".to_string(),
                label: "Text".to_string(),
                default: "initial".to_string(),
            })
            .with_control(DialogControl::Table {
                id: "tbl".to_string(),
                label: None,
                headers: vec!["Col".to_string()],
                rows: vec![vec!["Row1".to_string()]],
                allow_add: true,
                allow_delete: true,
            })
            .with_control(DialogControl::Button {
                id: "btn_clear".to_string(),
                label: "Clear".to_string(),
                action: Some("clear".to_string()),
                align_h: None,
                width: None,
            })
            .with_control(DialogControl::Button {
                id: "btn_reset".to_string(),
                label: "Reset".to_string(),
                action: Some("reset".to_string()),
                align_h: None,
                width: None,
            })
            .with_control(DialogControl::Button {
                id: "btn_close".to_string(),
                label: "Close".to_string(),
                action: Some("close".to_string()),
                align_h: None,
                width: None,
            });

        app.open_plugin_dialog(def);

        // Mutate text value, then test "clear" button fallback
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::TextChange(
            "txt".to_string(),
            "modified".to_string(),
        )));
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
            "btn_clear".to_string(),
            Some("clear".to_string()),
        )));
        assert!(app
            .plugins.plugin_dialog_state
            .as_ref()
            .unwrap()
            .table_values
            .get("tbl")
            .unwrap()
            .is_empty());
        assert_eq!(
            app.plugins.plugin_dialog_state
                .as_ref()
                .unwrap()
                .text_values
                .get("txt")
                .unwrap(),
            "modified"
        );

        // Test "reset" button fallback restores initial defaults
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
            "btn_reset".to_string(),
            Some("reset".to_string()),
        )));
        assert_eq!(
            app.plugins.plugin_dialog_state
                .as_ref()
                .unwrap()
                .text_values
                .get("txt")
                .unwrap(),
            "initial"
        );
        assert_eq!(
            app.plugins.plugin_dialog_state
                .as_ref()
                .unwrap()
                .table_values
                .get("tbl")
                .unwrap()
                .len(),
            1
        );

        // Test "close" button fallback closes the dialog
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
            "btn_close".to_string(),
            Some("close".to_string()),
        )));
        assert!(app.plugins.plugin_dialog_state.is_none());
    }

    #[test]
    fn interactive_dialog_autolisp_exact_flow() {
        use crate::command::CadCommand;
        use ocs_plugin_api::dialog::*;

        let mut app = fresh();
        let opening_tab = app.active_tab;

        // Command simulating interactive AutoLISP callback
        struct MockLispCommand {
            received_events: Vec<DialogEvent>,
        }
        impl CadCommand for MockLispCommand {
            fn name(&self) -> &'static str {
                "TESTDIALOG"
            }
            fn prompt(&self) -> String {
                String::new()
            }
            fn on_point(&mut self, _pt: glam::DVec3) -> crate::command::CmdResult {
                crate::command::CmdResult::Done
            }
            fn on_enter(&mut self) -> crate::command::CmdResult {
                crate::command::CmdResult::Done
            }

            fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
                Some(self)
            }

            fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
                Some(self)
            }
        }

        impl crate::command::DialogCommand for MockLispCommand {
            fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
                self.received_events.push(event.clone());
                let mut updates = std::collections::HashMap::new();

                if event.action == "pick" {
                    // Like interactive_dialog_test.lsp:
                    // (setq picked (oca-get "picker" values))
                    // (setq current-tbl (oca-get "tbl_files" values))
                    let picked = event
                        .current_values
                        .get("picker")
                        .and_then(|v| match v {
                            DialogValue::FilePath(p) => Some(p.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let mut tbl = event
                        .current_values
                        .get("tbl_files")
                        .and_then(|v| match v {
                            DialogValue::Table(rows) => Some(rows.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();

                    if !picked.is_empty() {
                        tbl.push(vec![picked, "Active".to_string()]);
                        updates.insert("tbl_files".to_string(), DialogValue::Table(tbl.clone()));
                        updates.insert("picker".to_string(), DialogValue::FilePath(String::new()));
                        updates.insert(
                            "lbl_status".to_string(),
                            DialogValue::Text(format!("Added file. Total in list: {}", tbl.len())),
                        );
                        return DialogActionResponse::UpdateValues(updates);
                    }
                } else if event.control_id == "btn_clear" {
                    // Empty list clears table:
                    updates.insert("tbl_files".to_string(), DialogValue::Table(Vec::new()));
                    updates.insert(
                        "lbl_status".to_string(),
                        DialogValue::Text("List cleared. 0 items in table.".to_string()),
                    );
                    return DialogActionResponse::UpdateValues(updates);
                } else if event.control_id == "btn_inspect" {
                    let mode = event
                        .current_values
                        .get("cmb_mode")
                        .and_then(|v| match v {
                            DialogValue::Choice { text, .. } => Some(text.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let log = event
                        .current_values
                        .get("chk_log")
                        .and_then(|v| match v {
                            DialogValue::Bool(b) => Some(*b),
                            _ => None,
                        })
                        .unwrap_or(false);
                    updates.insert(
                        "lbl_status".to_string(),
                        DialogValue::Text(format!(
                            "Active Mode: \"{}\" | Console Log: {}",
                            mode,
                            if log { "ON" } else { "OFF" }
                        )),
                    );
                    return DialogActionResponse::UpdateValues(updates);
                }

                DialogActionResponse::None
            }
        }

        app.tabs[opening_tab].active_cmd = Some(Box::new(MockLispCommand {
            received_events: Vec::new(),
        }));

        let def = DialogDef::new("AutoLISP Reactive Dialog Test")
            .with_control(DialogControl::Label {
                id: "lbl_status".to_string(),
                text: "Ready - Pick a file or click buttons to test reactivity".to_string(),
                align_h: None,
            })
            .with_control(DialogControl::FilePicker {
                id: "picker".to_string(),
                label: "Pick LISP File".to_string(),
                default_path: String::new(),
                filter_name: "AutoLISP (*.lsp)".to_string(),
                extensions: vec!["lsp".to_string()],
                save: false,
            })
            .with_control(DialogControl::Button {
                id: "btn_clear".to_string(),
                label: "Clear List".to_string(),
                action: Some("clear_action".to_string()),
                align_h: None,
                width: None,
            })
            .with_control(DialogControl::Table {
                id: "tbl_files".to_string(),
                label: Some("Configured Scripts".to_string()),
                headers: vec!["File Path".to_string(), "Status".to_string()],
                rows: vec![
                    vec!["C:/example/first.lsp".to_string(), "Active".to_string()],
                    vec!["C:/example/second.lsp".to_string(), "Active".to_string()],
                ],
                allow_add: true,
                allow_delete: true,
            })
            .with_control(DialogControl::Choice {
                id: "cmb_mode".to_string(),
                label: "Execution Mode".to_string(),
                options: vec![
                    "Standard".to_string(),
                    "Fast".to_string(),
                    "Debug".to_string(),
                ],
                default_index: 0,
            })
            .with_control(DialogControl::Checkbox {
                id: "chk_log".to_string(),
                label: "Log to Console".to_string(),
                default: true,
            })
            .with_control(DialogControl::Button {
                id: "btn_inspect".to_string(),
                label: "Inspect State".to_string(),
                action: Some("inspect_action".to_string()),
                align_h: None,
                width: None,
            });

        app.open_plugin_dialog_on_tab(opening_tab, def, None);

        // 1. Verify initial status text
        assert_eq!(
            app.plugins.plugin_dialog_state
                .as_ref()
                .unwrap()
                .text_values
                .get("lbl_status")
                .unwrap(),
            "Ready - Pick a file or click buttons to test reactivity"
        );

        // 2. Simulate FilePicked event
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::FilePicked(
            "picker".to_string(),
            Some(std::path::PathBuf::from("C:/test/third.lsp")),
        )));

        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(state.table_values.get("tbl_files").unwrap().len(), 3);
        assert_eq!(state.file_values.get("picker").unwrap(), "");
        assert_eq!(
            state.text_values.get("lbl_status").unwrap(),
            "Added file. Total in list: 3"
        );

        // 3. Inspect State button with custom action string
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
            "btn_inspect".to_string(),
            Some("inspect_action".to_string()),
        )));
        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(
            state.text_values.get("lbl_status").unwrap(),
            "Active Mode: \"Standard\" | Console Log: ON"
        );

        // 4. Clear List button with custom action string
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
            "btn_clear".to_string(),
            Some("clear_action".to_string()),
        )));
        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(state.table_values.get("tbl_files").unwrap().len(), 0);
        assert_eq!(
            state.text_values.get("lbl_status").unwrap(),
            "List cleared. 0 items in table."
        );

        // 5. Inspect State button with None action (defaulting to click)
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
            "btn_inspect".to_string(),
            None,
        )));
        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(
            state.text_values.get("lbl_status").unwrap(),
            "Active Mode: \"Standard\" | Console Log: ON"
        );

        // 6. Clear List button with None action (defaulting to click)
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
            "btn_clear".to_string(),
            None,
        )));
        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(state.table_values.get("tbl_files").unwrap().len(), 0);
        assert_eq!(
            state.text_values.get("lbl_status").unwrap(),
            "List cleared. 0 items in table."
        );
    }

    /// A date field (API v33): its calendar opens at the month the field
    /// names, steps between months, and a picked day goes into the field in
    /// the plugin's format and reaches the command as a "pick"; typing is a
    /// "change" as in a text field, and the calendar then opens there.
    #[test]
    fn interactive_dialog_date_field_picks_a_day_from_its_calendar() {
        use crate::command::{CadCommand, CmdResult};
        use crate::ui::window::date_field::DateMsg;
        use ocs_plugin_api::dialog::{
            DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue,
        };
        use std::sync::{Arc, Mutex};

        struct DateCmd {
            events: Arc<Mutex<Vec<DialogEvent>>>,
        }
        impl CadCommand for DateCmd {
            fn name(&self) -> &'static str {
                "DATETEST"
            }
            fn prompt(&self) -> String {
                "Date test".to_string()
            }
            fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
                CmdResult::Cancel
            }
            fn on_enter(&mut self) -> CmdResult {
                CmdResult::Cancel
            }

            fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
                Some(self)
            }

            fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
                Some(self)
            }
        }

        impl crate::command::DialogCommand for DateCmd {
            fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
                self.events.lock().unwrap().push(event);
                DialogActionResponse::None
            }
        }

        let events = Arc::new(Mutex::new(Vec::new()));
        let mut app = fresh();
        let i = app.active_tab;
        app.tabs[i].active_cmd = Some(Box::new(DateCmd {
            events: events.clone(),
        }));
        app.open_plugin_dialog(DialogDef::new("Sheet").with_control(DialogControl::Date {
            id: "issued".to_string(),
            label: "Issued".to_string(),
            default: "26.11.2026".to_string(),
            format: "DD.MM.YYYY".to_string(),
        }));
        let date = |app: &mut OpenCADStudio, msg| {
            let _ = app.update(Message::PluginDialog(PluginDialogMsg::Date("issued".to_string(), msg)));
        };
        let open = |app: &OpenCADStudio| {
            app.plugins.plugin_dialog_state
                .as_ref()
                .unwrap()
                .open_calendar
                .clone()
        };

        date(&mut app, DateMsg::Toggle);
        assert_eq!(open(&app), Some(("issued".to_string(), 2026, 11)));
        date(&mut app, DateMsg::Month(2026, 12));
        assert_eq!(open(&app), Some(("issued".to_string(), 2026, 12)));
        date(&mut app, DateMsg::Pick("03.12.2026".to_string()));
        assert_eq!(open(&app), None);
        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(state.text_values.get("issued").unwrap(), "03.12.2026");
        assert_eq!(
            state.collect_response_map().get("issued"),
            Some(&DialogValue::Text("03.12.2026".to_string()))
        );
        {
            let events = events.lock().unwrap();
            let last = events.last().unwrap();
            assert_eq!(
                (last.control_id.as_str(), last.action.as_str()),
                ("issued", "pick")
            );
            assert_eq!(
                last.value,
                Some(DialogValue::Text("03.12.2026".to_string()))
            );
        }

        let _ = app.update(Message::PluginDialog(PluginDialogMsg::TextChange(
            "issued".to_string(),
            "1.2.2027".to_string(),
        )));
        assert_eq!(events.lock().unwrap().last().unwrap().action, "change");
        date(&mut app, DateMsg::Toggle);
        assert_eq!(open(&app), Some(("issued".to_string(), 2027, 2)));
        date(&mut app, DateMsg::Close);
        assert_eq!(open(&app), None);
        assert!(app.plugins.plugin_dialog_state.is_some(), "the dialog stays open");

        // Escape closes the open calendar first, the dialog only after.
        date(&mut app, DateMsg::Toggle);
        app.active_modal = Some(crate::app::ModalKind::PluginDialog);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert_eq!(open(&app), None);
        assert!(
            app.plugins.plugin_dialog_state.is_some(),
            "Esc closed the calendar only"
        );

        // The calendar closes on Escape itself and passes the key on: that
        // Escape is the calendar's too.
        date(&mut app, DateMsg::Toggle);
        date(&mut app, DateMsg::Close);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert!(
            app.plugins.plugin_dialog_state.is_some(),
            "the calendar's Escape left the dialog open"
        );
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert!(app.plugins.plugin_dialog_state.is_none(), "the next Esc closes it");
    }

    /// A text field in a dialog reports each edit to the command as a
    /// "change" with its text, as a panel's text field and a dialog's file
    /// field do, so the command can follow the input: here it keeps a count
    /// label in step. A Number field reports its text as typed.
    #[test]
    fn interactive_dialog_text_field_reports_each_edit() {
        use crate::command::{CadCommand, CmdResult};
        use ocs_plugin_api::dialog::{
            DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue,
        };
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};

        struct FilterCmd {
            events: Arc<Mutex<Vec<DialogEvent>>>,
        }

        impl CadCommand for FilterCmd {
            fn name(&self) -> &'static str {
                "FILTERTEST"
            }
            fn prompt(&self) -> String {
                "Filter test".to_string()
            }
            fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
                CmdResult::Cancel
            }
            fn on_enter(&mut self) -> CmdResult {
                CmdResult::Cancel
            }

            fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
                Some(self)
            }

            fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
                Some(self)
            }
        }

        impl crate::command::DialogCommand for FilterCmd {
            fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
                self.events.lock().unwrap().push(event.clone());
                match (
                    event.control_id.as_str(),
                    event.action.as_str(),
                    event.value,
                ) {
                    ("filter", "change", Some(DialogValue::Text(t))) => {
                        let n = ["alpha", "beta", "alphabet"]
                            .iter()
                            .filter(|name| name.contains(t.as_str()))
                            .count();
                        DialogActionResponse::UpdateValues(HashMap::from([(
                            "count".to_string(),
                            DialogValue::Text(format!("{n} match")),
                        )]))
                    }
                    _ => DialogActionResponse::None,
                }
            }
        }

        let events = Arc::new(Mutex::new(Vec::new()));
        let mut app = fresh();
        let i = app.active_tab;
        app.tabs[i].active_cmd = Some(Box::new(FilterCmd {
            events: events.clone(),
        }));
        app.open_plugin_dialog(
            DialogDef::new("Filter")
                .with_control(DialogControl::Text {
                    id: "filter".to_string(),
                    label: "Name".to_string(),
                    default: String::new(),
                })
                .with_control(DialogControl::Number {
                    id: "size".to_string(),
                    label: "Size".to_string(),
                    default: 1.0,
                    min: None,
                    max: None,
                    step: None,
                })
                .with_control(DialogControl::Label {
                    id: "count".to_string(),
                    text: "3 match".to_string(),
                    align_h: None,
                }),
        );

        for typed in ["a", "al", "alp"] {
            let _ = app.update(Message::PluginDialog(PluginDialogMsg::TextChange(
                "filter".to_string(),
                typed.to_string(),
            )));
        }
        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(state.text_values.get("filter").unwrap(), "alp");
        assert_eq!(state.text_values.get("count").unwrap(), "2 match");
        {
            let events = events.lock().unwrap();
            assert_eq!(events.len(), 3);
            let last = events.last().unwrap();
            assert_eq!(last.action, "change");
            assert_eq!(last.value, Some(DialogValue::Text("alp".to_string())));
            assert_eq!(
                last.current_values.get("filter"),
                Some(&DialogValue::Text("alp".to_string()))
            );
        }

        let _ = app.update(Message::PluginDialog(PluginDialogMsg::TextChange(
            "size".to_string(),
            "2.".to_string(),
        )));
        let events = events.lock().unwrap();
        let last = events.last().unwrap();
        assert_eq!(last.control_id, "size");
        assert_eq!(last.value, Some(DialogValue::Text("2.".to_string())));
        assert_eq!(
            last.current_values.get("size"),
            Some(&DialogValue::Number(2.0))
        );
        assert!(app.plugins.plugin_dialog_state.is_some(), "the dialog stays open");
    }
}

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
