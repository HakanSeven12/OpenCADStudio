//! The Blocks palette on the app side: tabs, the recent / favorite lists,
//! library folders, the insertion options, click and drag insertion, and the
//! block context menu.

use std::path::{Path, PathBuf};

use crate::app::settings::PaletteBlockRef;
use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand, CmdResult, InputKind};
use crate::modules::insert::insert_block::{BlockCatalog, InsertBlockCommand};
use crate::ui::window::block_palette::{
    BlockEntry, BlockPaletteMsg, BlockPreview, ChangeHint, ExternalBlockLoad, Item, LibraryEntry,
    MenuAction, OptionMsg, Tab,
};
use glam::DVec3;
use iced::Task;
use crate::ui::messages::DocumentFileMsg;

/// A one-line prompt for a palette block's new name. The answer runs
/// through the shared `RENAME` dispatcher, so the palette, the command
/// line and plugins all re-key the definition and its references the
/// same way.
struct PaletteBlockRenameCommand {
    old: String,
}

impl CadCommand for PaletteBlockRenameCommand {
    fn name(&self) -> &'static str {
        "BLOCKRENAME"
    }

    fn prompt(&self) -> String {
        crate::t!("Enter new block name <%{old}>:", old = self.old.as_str()).into_owned()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::FreeText
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim();
        if value.is_empty() {
            return None;
        }
        Some(CmdResult::Dispatch(format!(
            "RENAME BLOCK {} {value}",
            self.old
        )))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

/// Library folders remembered in the Libraries list.
const MAX_LIBRARIES: usize = 10;

fn now_secs() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Block".to_string())
}

fn is_drawing(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("dwg") || e.eq_ignore_ascii_case("dxf"))
}

impl OpenCADStudio {
    /// Where the Libraries tab's Browse buttons start: the library the path
    /// box shows (the folder of a library drawing), else the folder on show,
    /// else the one the tab comes back to. `None` when none is a folder.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn library_browse_start(&self) -> Option<PathBuf> {
        let palette = &self.block_dialogs.block_palette;
        palette
            .libraries
            .first()
            .map(PathBuf::from)
            .into_iter()
            .chain(palette.library_dir.clone())
            .chain(palette.library_resume.clone())
            .map(|dir| match dir.is_file() {
                true => dir.parent().map(Path::to_path_buf).unwrap_or(dir),
                false => dir,
            })
            .find(|dir| dir.is_dir())
            // The system's dialog takes full paths only.
            .and_then(|dir| std::path::absolute(dir).ok())
    }

    pub(super) fn on_block_palette(&mut self, m: BlockPaletteMsg) -> Task<Message> {
        let Some(m) = self.block_dialogs.block_palette.edit(m) else {
            return Task::none();
        };
        match m {
            BlockPaletteMsg::Tab(tab) => {
                let task = self.show_block_palette_tab(tab);
                self.persist_settings_if_changed();
                return task;
            }
            BlockPaletteMsg::View(v) => {
                self.block_dialogs.block_palette.view = v;
                self.persist_settings_if_changed();
            }
            BlockPaletteMsg::Refresh => self.refresh_block_palette(),
            // Web: read the picked file's bytes and parse them right away —
            // the picker's name-only path has nothing behind it to read later.
            #[cfg(target_arch = "wasm32")]
            BlockPaletteMsg::PickFile => return Self::on_block_palette_pick_file(),
            #[cfg(target_arch = "wasm32")]
            BlockPaletteMsg::FilePickedDoc(Ok((name, document))) => return self.on_block_palette_file_picked_doc(name, document),
            #[cfg(target_arch = "wasm32")]
            BlockPaletteMsg::FilePickedDoc(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line.push_error(&e);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            BlockPaletteMsg::PickFile => return Self::on_block_palette_pick_file(),
            BlockPaletteMsg::FilePicked(Ok(path)) => {
                return self.palette_insert(Item::File(path), None)
            }
            BlockPaletteMsg::FilePicked(Err(e)) | BlockPaletteMsg::LibraryPicked(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line.push_error(&e);
                }
            }
            BlockPaletteMsg::Option(o) => self.on_block_option(o),
            // Browsers expose no folder picker.
            #[cfg(target_arch = "wasm32")]
            BlockPaletteMsg::LibraryBrowse | BlockPaletteMsg::LibraryBrowseDrawing => {}
            #[cfg(not(target_arch = "wasm32"))]
            BlockPaletteMsg::LibraryBrowseDrawing => return self.on_block_palette_library_browse_drawing(),
            #[cfg(not(target_arch = "wasm32"))]
            BlockPaletteMsg::LibraryBrowse => return self.on_block_palette_library_browse(),
            BlockPaletteMsg::LibraryPicked(Ok(path)) => return self.open_block_library(path),
            BlockPaletteMsg::LibrarySelect(path) => {
                return self.open_block_library(PathBuf::from(path))
            }
            BlockPaletteMsg::LibraryUp => return self.on_block_palette_library_up(),
            BlockPaletteMsg::Release(item) => return self.on_block_palette_release(item),
            BlockPaletteMsg::Menu(item, action) => return self.on_block_menu(item, action),
            BlockPaletteMsg::Thumbnails(read) => self.apply_palette_thumbnails(read),
            BlockPaletteMsg::LibraryDrawingLoaded(ticket, dir, result) => return self.on_block_palette_library_drawing_loaded(ticket, dir, result),
            BlockPaletteMsg::ExternalBlockLoaded(ticket, tab_id, action, result) => {
                return self.finish_external_block_load(ticket, tab_id, action, result);
            }
            // `BlockPalette::edit` applied the rest.
            _ => {}
        }
        Task::none()
    }

    #[cfg(target_arch = "wasm32")]
    fn on_block_palette_pick_file() -> Task<Message> {
        Task::perform(
            async {
                crate::io::pick_and_parse_web(
                    crate::t!("Select Drawing to Insert as Block").as_ref(),
                    crate::t!("DWG/DXF Files").as_ref(),
                    &["dwg", "dxf", "DWG", "DXF"],
                )
                .await
                .and_then(|picked| picked.ok_or_else(|| "Cancelled".to_string()))
            },
            |r| Message::BlockPalette(BlockPaletteMsg::FilePickedDoc(r)),
        )
    }

    /// Web: the picked drawing arrived already parsed from the picker's
    /// bytes — a name-only path has nothing behind it to read later.
    #[cfg(target_arch = "wasm32")]
    fn on_block_palette_file_picked_doc(
        &mut self,
        name: String,
        document: document::Document,
    ) -> Task<Message> {
        let stem = std::path::Path::new(&name)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Block".to_string());
        match self.import_document_block(document, stem, false) {
            Ok(name) => {
                self.refresh_block_palette();
                return self.start_palette_insert(&name, None);
            }
            Err(e) => self.command_line.push_error(&e),
        }
        Task::none()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_block_palette_pick_file() -> Task<Message> {
        Task::perform(
            async {
                let handle = crate::sys::FileDialog::new()
                    .set_title(crate::t!("Select Drawing to Insert as Block").as_ref())
                    .add_filter(
                        crate::t!("DWG/DXF Files").as_ref(),
                        &["dwg", "dxf", "DWG", "DXF"],
                    )
                    .pick_file()
                    .await;
                match handle {
                    Some(h) => Ok(crate::sys::handle_path(&h)),
                    None => Err("Cancelled".to_string()),
                }
            },
            |r| Message::BlockPalette(BlockPaletteMsg::FilePicked(r)),
        )
    }

    /// Pick a drawing whose blocks the Libraries tab lists.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_block_palette_library_browse_drawing(&mut self) -> Task<Message> {
        let start = self.library_browse_start();
        Task::perform(
            async move {
                let mut dialog = crate::sys::FileDialog::new();
                if let Some(start) = start {
                    dialog = dialog.set_directory(start);
                }
                match dialog
                    .set_title(crate::t!("Select a Drawing to List Its Blocks").as_ref())
                    .add_filter(
                        crate::t!("DWG/DXF Files").as_ref(),
                        &["dwg", "dxf", "DWG", "DXF"],
                    )
                    .pick_file()
                    .await
                {
                    Some(h) => Ok(crate::sys::handle_path(&h)),
                    None => Err("Cancelled".to_string()),
                }
            },
            |r| Message::BlockPalette(BlockPaletteMsg::LibraryPicked(r)),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_block_palette_library_browse(&mut self) -> Task<Message> {
        // Starts in the library the path box shows.
        let start = self.library_browse_start();
        Task::perform(
            async move {
                let mut dialog = crate::sys::FileDialog::new();
                if let Some(start) = start {
                    dialog = dialog.set_directory(start);
                }
                match dialog
                    .set_title(crate::t!("Select a Block Library Folder").as_ref())
                    .pick_folder()
                    .await
                {
                    Some(h) => Ok(crate::sys::handle_path(&h)),
                    None => Err("Cancelled".to_string()),
                }
            },
            |r| Message::BlockPalette(BlockPaletteMsg::LibraryPicked(r)),
        )
    }

    fn on_block_palette_library_up(&mut self) -> Task<Message> {
        if let Some(parent) = self
            .block_dialogs.block_palette
            .library_dir
            .as_ref()
            .and_then(|d| d.parent())
        {
            let parent = parent.to_path_buf();
            let task = self.list_block_library(parent);
            self.persist_settings_if_changed();
            return task;
        }
        Task::none()
    }

    fn on_block_palette_release(&mut self, item: Item) -> Task<Message> {
        if self.block_dialogs.block_palette.pressed.take().as_ref() == Some(&item) {
            return match item {
                Item::Folder(dir) => {
                    let task = self.list_block_library(dir);
                    self.persist_settings_if_changed();
                    task
                }
                item => self.palette_insert(item, None),
            };
        }
        Task::none()
    }

    /// Block list of a library drawing read off the UI thread.
    /// A library drawing read: each block's name with its preview wires.
    fn on_block_palette_library_drawing_loaded(
        &mut self,
        ticket: u64,
        dir: PathBuf,
        result: Result<Vec<(String, Vec<crate::scene::model::wire_model::WireModel>)>, String>,
    ) -> Task<Message> {
        if ticket != self.block_dialogs.library_read_ticket {
            return Task::none();
        }
        match result {
            Ok(blocks) => {
                // The previews were drawn with the read, so the list
                // shows them without the block being in this drawing.
                let source = dir.display().to_string();
                let mut names = Vec::with_capacity(blocks.len());
                for (name, wires) in blocks {
                    let preview = BlockPreview::pending();
                    preview.fill(wires);
                    self.block_dialogs.block_palette.ref_wires.insert(
                        format!("{source}|{}", name.to_ascii_uppercase()),
                        std::rc::Rc::new(preview),
                    );
                    names.push(name);
                }
                self.block_dialogs.block_palette.library_entries = names
                    .into_iter()
                    .map(|name| LibraryEntry {
                        path: dir.clone(),
                        folder: false,
                        thumb: None,
                        block: Some(name),
                    })
                    .collect();
                self.block_dialogs.block_palette.library_dir = Some(dir);
            }
            Err(e) => self.command_line.push_error(&e),
        }
        Task::none()
    }

    /// BLOCKSPALETTE: open (expanded) on `tab`, or on the tab it was left on.
    pub(crate) fn open_blocks_palette(&mut self, tab: Option<Tab>) -> Task<Message> {
        self.panels_shown.show_block_palette = true;
        self.dock_reveal(crate::ui::dock::PanelId::BlockPalette);
        self.show_block_palette_tab(tab.unwrap_or(self.block_dialogs.block_palette.tab))
    }

    fn show_block_palette_tab(&mut self, tab: Tab) -> Task<Message> {
        self.block_dialogs.block_palette.tab = tab;
        let mut task = Task::none();
        if tab == Tab::Libraries && self.block_dialogs.block_palette.library_dir.is_none() {
            let start = Some(self.prefs.block_navigate.trim())
                .filter(|p| !p.is_empty() && *p != "." && Path::new(p).is_dir())
                .map(PathBuf::from)
                .or_else(|| self.block_dialogs.block_palette.library_resume.take())
                .or_else(|| self.block_dialogs.block_palette.libraries.first().map(PathBuf::from));
            if let Some(dir) = start {
                task = self.list_block_library(dir);
            }
        }
        // Rebuilt only when the drawing's blocks changed since the last
        // build; Recent / Favorites may still need a drawing's thumbnail.
        if self.block_palette_stale() {
            self.refresh_block_palette();
        } else {
            self.load_palette_drawing_thumbs();
        }
        task
    }

    fn open_block_library(&mut self, root: PathBuf) -> Task<Message> {
        let key = root.display().to_string();
        let libraries = &mut self.block_dialogs.block_palette.libraries;
        libraries.retain(|l| l != &key);
        libraries.insert(0, key);
        libraries.truncate(MAX_LIBRARIES);
        let task = self.list_block_library(root);
        self.persist_settings_if_changed();
        task
    }

    /// List the library folder again when `written`, a new file, is in it.
    pub(super) fn relist_block_library(&mut self, written: &Path) -> Task<Message> {
        let Some(dir) = self.block_dialogs.block_palette.library_dir.clone() else {
            return Task::none();
        };
        let full = |p: &Path| std::fs::canonicalize(p).ok();
        if dir.is_dir() && written.parent().and_then(full) == full(&dir) {
            return self.list_block_library(dir);
        }
        Task::none()
    }

    /// Show `dir`: its sub-folders, then its drawings, each by name. A
    /// drawing shows its blocks (read off the UI thread).
    fn list_block_library(&mut self, dir: PathBuf) -> Task<Message> {
        self.block_dialogs.library_read_ticket =
            self.block_dialogs.library_read_ticket.wrapping_add(1);
        let ticket = self.block_dialogs.library_read_ticket;
        if is_drawing(&dir) && dir.is_file() {
            let work_dir = dir.clone();
            return super::file::background_task(
                crate::t!("Libraries"),
                move || {
                    let doc = crate::io::load_file(&work_dir)?;
                    use document::TableEntry;
                    let mut names: Vec<String> = doc
                        .block_records
                        .iter()
                        .filter(|br| !br.is_standard() && !br.is_layout() && !br.is_anonymous())
                        .map(|br| br.name.clone())
                        .collect();
                    names.sort_by_key(|name| name.to_lowercase());
                    let mut scene = crate::scene::Scene::new();
                    scene.session.document = doc;
                    Ok(names
                        .into_iter()
                        .map(|name| {
                            let wires = scene.block_preview_wires(&name);
                            (name, wires)
                        })
                        .collect())
                },
                move |result| {
                    Message::BlockPalette(BlockPaletteMsg::LibraryDrawingLoaded(
                        ticket, dir, result,
                    ))
                },
            );
        }
        let mut entries: Vec<LibraryEntry> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                // Hidden folders (".name") hold tool data, not blocks.
                if e.file_name().to_string_lossy().starts_with('.') {
                    return None;
                }
                if path.is_dir() {
                    Some(LibraryEntry {
                        path,
                        folder: true,
                        thumb: None,
                        block: None,
                    })
                } else if is_drawing(&path) {
                    // The thumbnail is read in the background.
                    Some(LibraryEntry {
                        path,
                        folder: false,
                        thumb: None,
                        block: None,
                    })
                } else {
                    None
                }
            })
            .collect();
        entries.sort_by_key(|e| {
            (
                !e.folder,
                e.path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase()),
            )
        });
        self.block_dialogs.block_palette
            .thumb_requests
            .extend(entries.iter().filter(|e| !e.folder).map(|e| e.path.clone()));
        self.block_dialogs.block_palette.library_dir = Some(dir);
        self.block_dialogs.block_palette.library_entries = entries;
        Task::none()
    }

    fn on_block_option(&mut self, o: OptionMsg) {
        let p = &mut self.block_dialogs.block_palette;
        // A scale is a factor (arithmetic, no unit names). The rotation is a
        // setting kept in degrees for every drawing, so a plain number stays
        // degrees whatever the drawing's angle unit; a unit name converts.
        let factor = |t: &str| {
            crate::entities::common::parse_prop(t, crate::entities::common::PropKind::Factor)
        };
        let degrees = |t: &str| {
            factor(t).or_else(|| crate::entities::common::parse_typed_angle(t).map(f64::to_degrees))
        };
        match o {
            OptionMsg::InsertionPoint(v) => p.options.insertion_point = v,
            OptionMsg::Scale(v) => p.options.scale = v,
            OptionMsg::Uniform(v) => p.options.uniform = v,
            OptionMsg::Rotation(v) => p.options.rotation = v,
            OptionMsg::AutoPlacement(v) => p.options.auto_placement = v,
            OptionMsg::Repeat(v) => p.options.repeat = v,
            OptionMsg::Explode(v) => p.options.explode = v,
            OptionMsg::X(t) => {
                if let Some(v) = factor(&t).filter(|v| *v != 0.0) {
                    p.options.x = v;
                }
                p.option_text[0] = t;
            }
            OptionMsg::Y(t) => {
                if let Some(v) = factor(&t).filter(|v| *v != 0.0) {
                    p.options.y = v;
                }
                p.option_text[1] = t;
            }
            OptionMsg::Z(t) => {
                if let Some(v) = factor(&t).filter(|v| *v != 0.0) {
                    p.options.z = v;
                }
                p.option_text[2] = t;
            }
            OptionMsg::Angle(t) => {
                if let Some(v) = degrees(&t) {
                    p.options.angle = v;
                }
                p.option_text[3] = t;
            }
        }
        self.persist_settings_if_changed();
    }

    /// Start placing `name` as a palette click would.
    #[cfg(test)]
    pub(super) fn start_block_placement(&mut self, name: &str) {
        let _ = self.start_palette_insert(name, None);
    }

    fn start_palette_insert(&mut self, name: &str, drop_at: Option<glam::DVec3>) -> Task<Message> {
        use crate::command::CadCommand;
        let i = self.active_tab;
        self.build_block_preview(name);
        let wires = self
            .block_dialogs.block_palette
            .current_entry(name)
            .and_then(|b| b.preview.wires().map(<[_]>::to_vec))
            .unwrap_or_else(|| self.tabs[i].scene.block_preview_wires(name));
        let mut options = self.block_dialogs.block_palette.options.clone();
        // With the insertion point specified on screen (the palette's
        // default) a dropped block stays at the cursor like a clicked one, so
        // the point can be picked or typed (`0,0`, or 0 Tab 0 with dynamic
        // input) – the way other CAD programs carry on with an insert after a
        // drag. Without it the block goes in where it lands.
        let drop_at = drop_at.filter(|_| !options.insertion_point);
        if drop_at.is_some() {
            // A dropped block goes in where it lands with the fixed values.
            options.insertion_point = false;
            options.scale = false;
            options.rotation = false;
            options.repeat = false;
        }
        let mut cmd = InsertBlockCommand::palette(name.to_string(), wires, &options);
        if let Some(record) = self.tabs[i].scene.session.document.block_records.get(name) {
            let doc = &self.tabs[i].scene.session.document;
            cmd.set_insertion_points(
                crate::scene::render_graph::block_base_point(doc, name),
                crate::scene::block_grips::insertion_points(doc, record.handle),
            );
        }
        if let Some(point) = drop_at {
            cmd.set_point(point);
        }
        self.reset_command_start_state(i);
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        cmd.set_working_plane(plane);
        let first = cmd.initial();
        let prompt = cmd.prompt();
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        self.block_dialogs.block_palette.placing = Some(name.to_string());
        match first {
            Some(result) => self.apply_cmd_result(result),
            None => {
                self.command_line.push_info(&prompt);
                // Like a typed command: the dynamic-input boxes and the block
                // at the cursor are there at once, without first moving the
                // mouse, so a point can be typed straight after the drop.
                self.sync_dyn_fields();
                self.refresh_active_cmd_preview(i);
                self.focus_cmd_input()
            }
        }
    }

    /// Insert `item` (a click, or a drop at `drop_at`), bringing its block
    /// into the drawing first on a worker thread when it lives elsewhere.
    pub(crate) fn palette_insert(
        &mut self,
        item: Item,
        drop_at: Option<glam::DVec3>,
    ) -> Task<Message> {
        let drop_arr = drop_at.map(|p| p.to_array());
        match &item {
            Item::Current(name) => self.start_palette_insert(name, drop_at),
            Item::Ref(r) if r.drawing => {
                let path = PathBuf::from(&r.source);
                let stem = file_stem(&path);
                if self.block_exists(&stem) && self.prefs.block_redefine_mode != 2 {
                    self.block_dialogs
                        .block_palette
                        .file_sources
                        .insert(stem.to_ascii_uppercase(), path.display().to_string());
                    return self.start_palette_insert(&stem, drop_at);
                }
                self.start_external_block_load(
                    path.clone(),
                    crate::t!("Insert Block"),
                    ExternalBlockLoad::InsertDrawing {
                        path,
                        redefine: true,
                        drop_at: drop_arr,
                    },
                )
            }
            Item::Ref(r) => {
                let elsewhere = !r.source.is_empty() && r.source != self.current_drawing_path();
                if self.block_exists(&r.name) && !(elsewhere && self.prefs.block_redefine_mode == 2) {
                    return self.start_palette_insert(&r.name, drop_at);
                }
                if !elsewhere {
                    self.command_line
                        .push_error(&crate::tf!("Block \"{}\" not found.", r.name));
                    return Task::none();
                }
                let redefine = self.block_exists(&r.name);
                self.start_external_block_load(
                    PathBuf::from(&r.source),
                    crate::t!("Insert Block"),
                    ExternalBlockLoad::InsertNamed {
                        block_name: r.name.clone(),
                        redefine,
                        drop_at: drop_arr,
                    },
                )
            }
            Item::File(path) => {
                let stem = file_stem(path);
                if self.block_exists(&stem) && self.prefs.block_redefine_mode != 2 {
                    self.block_dialogs
                        .block_palette
                        .file_sources
                        .insert(stem.to_ascii_uppercase(), path.display().to_string());
                    return self.start_palette_insert(&stem, drop_at);
                }
                self.start_external_block_load(
                    path.clone(),
                    crate::t!("Insert Block"),
                    ExternalBlockLoad::InsertDrawing {
                        path: path.clone(),
                        redefine: true,
                        drop_at: drop_arr,
                    },
                )
            }
            Item::Folder(_) => Task::none(),
        }
    }

    fn start_external_block_load(
        &mut self,
        source_path: PathBuf,
        context: impl Into<String>,
        action: ExternalBlockLoad,
    ) -> Task<Message> {
        self.block_dialogs.external_block_read_ticket =
            self.block_dialogs.external_block_read_ticket.wrapping_add(1);
        let ticket = self.block_dialogs.external_block_read_ticket;
        let tab_id = self.tabs[self.active_tab].id;
        super::file::background_task(
            context,
            move || crate::io::load_file(&source_path).map(Box::new),
            move |result| {
                Message::BlockPalette(BlockPaletteMsg::ExternalBlockLoaded(
                    ticket, tab_id, action, result,
                ))
            },
        )
    }

    fn finish_external_block_load(
        &mut self,
        ticket: u64,
        tab_id: u64,
        action: ExternalBlockLoad,
        result: Result<Box<document::Document>, String>,
    ) -> Task<Message> {
        if ticket != self.block_dialogs.external_block_read_ticket
            || self.tabs[self.active_tab].id != tab_id
            || self.tabs[self.active_tab].is_start
        {
            return Task::none();
        }
        let doc = match result {
            Ok(doc) => *doc,
            Err(e) => {
                self.command_line.push_error(&e);
                return Task::none();
            }
        };
        match action {
            ExternalBlockLoad::InsertDrawing {
                path,
                redefine,
                drop_at,
            } => {
                let stem = file_stem(&path);
                match self.import_document_block(doc, stem, redefine) {
                    Ok(name) => {
                        self.block_dialogs
                            .block_palette
                            .file_sources
                            .insert(name.to_ascii_uppercase(), path.display().to_string());
                        self.refresh_block_palette();
                        self.start_palette_insert(&name, drop_at.map(DVec3::from_array))
                    }
                    Err(e) => {
                        self.command_line.push_error(&e);
                        Task::none()
                    }
                }
            }
            ExternalBlockLoad::InsertNamed {
                block_name,
                redefine,
                drop_at,
            } => match self.import_block_definition(&doc, &block_name, redefine) {
                Ok(()) => {
                    self.refresh_block_palette();
                    self.start_palette_insert(&block_name, drop_at.map(DVec3::from_array))
                }
                Err(e) => {
                    self.command_line.push_error(&e);
                    Task::none()
                }
            },
            ExternalBlockLoad::RedefineDrawing { path } => {
                let stem = file_stem(&path);
                match self.import_document_block(doc, stem, true) {
                    Ok(name) => {
                        self.command_line
                            .push_output(&crate::tf!("Block \"{name}\" redefined."));
                        self.refresh_block_palette();
                    }
                    Err(e) => self.command_line.push_error(&e),
                }
                Task::none()
            }
            ExternalBlockLoad::RedefineNamed { block_name } => {
                match self.import_block_definition(&doc, &block_name, true) {
                    Ok(()) => {
                        self.command_line
                            .push_output(&crate::tf!("Block \"{block_name}\" redefined."));
                        self.refresh_block_palette();
                    }
                    Err(e) => self.command_line.push_error(&e),
                }
                Task::none()
            }
        }
    }

    fn block_exists(&self, name: &str) -> bool {
        self.tabs[self.active_tab]
            .scene
            .session.document
            .block_records
            .get(name)
            .is_some()
    }

    fn current_drawing_path(&self) -> String {
        self.tabs[self.active_tab]
            .current_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    }

    /// Bring block `name` (and what it needs) from `source` into the active
    /// drawing; with `redefine` an existing definition takes the source's.
    pub(in crate::app) fn import_block_definition(
        &mut self,
        source: &document::Document,
        name: &str,
        redefine: bool,
    ) -> Result<(), String> {
        self.import_block_definition_as("INSERT", source, name, redefine)
    }

    /// [`Self::import_block_definition`], with `label` naming its undo step.
    pub(in crate::app) fn import_block_definition_as(
        &mut self,
        label: &str,
        source: &document::Document,
        name: &str,
        redefine: bool,
    ) -> Result<(), String> {
        if source.block_records.get(name).is_none() {
            return Err(crate::tf!("Block \"{}\" not found.", name).into_owned());
        }
        let probe = document::EntityType::Insert(Box::new(document::entities::Insert::new(
            name.to_string(),
            document::types::Vector3::ZERO,
        )));
        let mut deps = crate::app::ClipboardDeps::capture(source, std::slice::from_ref(&probe));
        let i = self.active_tab;
        ocs_session::clipboard::anonymous::free_names(
            &self.tabs[i].scene.session.document,
            &mut deps,
            &mut [],
        );
        self.push_undo_snapshot(i, label.to_string());
        let document = &mut self.tabs[i].scene.session.document;
        let added_dim_styles =
            crate::app::command_driver::clipboard::merge_table_records(document, &deps);
        let apps =
            crate::app::command_driver::clipboard::eed_app_map(&self.tabs[i].scene.session.document, &deps);
        let mut created = Vec::new();
        let mut redefined = None;
        for def in &deps.blocks {
            let scene = &mut self.tabs[i].scene;
            let mut entities = def.entities.clone();
            for entity in &mut entities {
                crate::app::command_driver::clipboard::remap_eed_apps(entity, &apps);
            }
            crate::app::command_driver::clipboard::adopt_definitions(
                &mut scene.session.document,
                &deps,
                &mut entities,
            );
            if redefine && def.name.eq_ignore_ascii_case(name) {
                if let Err(err) = scene.redefine_block_raw(&def.name, def.base_point, entities) {
                    self.command_line.push_error(&err);
                    return Err(err);
                }
                redefined = Some(def);
            } else if scene.session.document.block_records.get(&def.name).is_none() {
                scene.define_block_raw(&def.name, def.base_point, entities);
                created.push(def);
            }
        }
        // A dynamic definition keeps its parameters and states.
        use crate::app::command_driver::clipboard::{
            block_record_map, import_block_def_graph, merge_mleader_styles,
            remap_insert_attributes, remap_mleader, remap_table_cell_blocks,
            repoint_added_dim_style_blocks, settle_block_defs,
        };
        use crate::scene::block_authoring::{detach_graph, members};
        let document = &mut self.tabs[i].scene.session.document;
        let records = block_record_map(document, &deps.blocks);
        if let Some(&record) = redefined.and_then(|def| records.get(&def.source)) {
            detach_graph(document, record);
        }
        // The members still name the source's blocks and styles.
        let named_here = merge_mleader_styles(document, &deps);
        let brought: Vec<_> = created.iter().copied().chain(redefined).collect();
        for def in &brought {
            let Some(&record) = records.get(&def.source) else {
                continue;
            };
            for member in members(document, record) {
                let Some(entity) = document.get_entity_mut(member) else {
                    continue;
                };
                remap_mleader(entity, &named_here);
                remap_insert_attributes(entity, &named_here);
                if let document::EntityType::Table(table) = entity {
                    remap_table_cell_blocks(table, &records);
                }
            }
            import_block_def_graph(document, def, &records);
        }
        settle_block_defs(document, &brought, &deps.toolset);
        repoint_added_dim_style_blocks(document, &deps, &added_dim_styles);
        let named = created.iter().map(|def| (def.source, def.name.as_str()));
        self.adopt_visibility_parameters(i, source, named);
        self.tabs[i].scene.populate_meshes_from_document();
        self.tabs[i].dirty = true;
        Ok(())
    }

    fn palette_ref(&self, item: &Item) -> Option<PaletteBlockRef> {
        let time = now_secs();
        match item {
            Item::Current(name) => Some(PaletteBlockRef {
                name: name.clone(),
                source: self.current_drawing_path(),
                time,
                drawing: false,
            }),
            Item::Ref(r) => Some(r.clone()),
            Item::File(path) => Some(PaletteBlockRef {
                name: file_stem(path),
                source: path.display().to_string(),
                time,
                drawing: true,
            }),
            Item::Folder(_) => None,
        }
    }

    fn on_block_menu(&mut self, item: Item, action: MenuAction) -> Task<Message> {
        match action {
            MenuAction::Insert => return self.palette_insert(item, None),
            // Opened as a drawing dropped on the window opens: a tab already
            // showing it comes to the front.
            MenuAction::OpenDrawing => {
                if let Some(path) = item.drawing() {
                    return self.update(Message::DocumentFile(DocumentFileMsg::FileDropped(path)));
                }
            }
            MenuAction::ShowBlocks => {
                if let Item::File(path) = item {
                    return self.list_block_library(path);
                }
            }
            MenuAction::Redefine => return self.on_block_menu_redefine(item),
            MenuAction::Favorite => return self.on_block_menu_favorite(item),
            MenuAction::Unfavorite => {
                if let Some(r) = self.palette_ref(&item) {
                    self.block_dialogs.block_palette.favorites.retain(|f| !same_block_ref(f, &r));
                    self.persist_settings_if_changed();
                }
            }
            MenuAction::Rename => {
                let name = item.name();
                let i = self.active_tab;
                self.tabs[i].active_cmd = Some(Box::new(PaletteBlockRenameCommand {
                    old: name.clone(),
                }));
                self.command_line
                    .push_info(&crate::tf!("Enter new block name <{name}>:"));
            }
            MenuAction::Edit => return self.on_block_menu_edit(item),
            MenuAction::ClearRecent => {
                self.block_dialogs.block_palette.recent.clear();
                self.persist_settings_if_changed();
            }
            MenuAction::Remove => return self.on_block_menu_remove(item),
        }
        Task::none()
    }

    fn on_block_menu_redefine(&mut self, item: Item) -> Task<Message> {
        match &item {
            Item::Ref(r) if r.drawing => {
                let path = PathBuf::from(&r.source);
                self.start_external_block_load(
                    path.clone(),
                    crate::t!("Redefine"),
                    ExternalBlockLoad::RedefineDrawing { path },
                )
            }
            Item::File(path) => {
                self.start_external_block_load(
                    path.clone(),
                    crate::t!("Redefine"),
                    ExternalBlockLoad::RedefineDrawing { path: path.clone() },
                )
            }
            Item::Ref(r) if !r.source.is_empty() => {
                self.start_external_block_load(
                    PathBuf::from(&r.source),
                    crate::t!("Redefine"),
                    ExternalBlockLoad::RedefineNamed {
                        block_name: r.name.clone(),
                    },
                )
            }
            _ => Task::none(),
        }
    }

    fn on_block_menu_favorite(&mut self, item: Item) -> Task<Message> {
        if let Some(r) = self.palette_ref(&item) {
            if !r.drawing && r.source == self.current_drawing_path() {
                self.build_block_preview(&r.name);
            }
            let favorites = &mut self.block_dialogs.block_palette.favorites;
            favorites.retain(|f| !same_block_ref(f, &r));
            favorites.insert(0, r);
            self.persist_settings_if_changed();
            // The blocks didn't change; only a favorite drawing's
            // thumbnail may be new.
            self.load_palette_drawing_thumbs();
        }
        Task::none()
    }

    fn on_block_menu_edit(&mut self, item: Item) -> Task<Message> {
        let name = item.name();
        let i = self.active_tab;
        let reference = self.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|e| match e {
                document::EntityType::Insert(ins)
                    if ins.block_name.eq_ignore_ascii_case(&name) =>
                {
                    Some(ins.common.handle)
                }
                _ => None,
            });
        match reference {
            Some(handle) => {
                return self.dispatch_command(&format!("BEDIT_BEGIN:{}", handle.value()))
            }
            None => self.command_line.push_error(&crate::tf!(
                "Block \"{name}\" has no reference in the drawing to edit."
            )),
        }
        Task::none()
    }

    fn on_block_menu_remove(&mut self, item: Item) -> Task<Message> {
        match self.block_dialogs.block_palette.tab {
            Tab::Current => {
                let name = item.name();
                let i = self.active_tab;
                let open_edits: Vec<document::Handle> = self.tabs[i]
                    .block_edits
                    .iter()
                    .map(|session| session.br_handle)
                    .collect();
                self.push_undo_snapshot(
                    i,
                    crate::app::tab_document::HistoryLabel::formatted(
                        format!("Delete block {name}"),
                        "delete-block",
                        name.to_owned().into(),
                    ),
                );
                let outcome = crate::scene::block_service::delete(
                    &mut self.tabs[i].scene,
                    &name,
                    crate::scene::block_service::DeleteOptions {
                        force: false,
                        open_edits: &open_edits,
                    },
                );
                match outcome {
                    Ok(_) => {
                        self.tabs[i].dirty = true;
                        self.command_line
                            .push_output(&crate::tf!("Block \"{name}\" removed."));
                        self.refresh_block_palette();
                    }
                    Err(error) => {
                        self.discard_last_undo_entry(i);
                        self.command_line.push_error(&error.to_string());
                    }
                }
            }
            Tab::Recent | Tab::Favorites => {
                if let Some(r) = self.palette_ref(&item) {
                    let list = if self.block_dialogs.block_palette.tab == Tab::Recent {
                        &mut self.block_dialogs.block_palette.recent
                    } else {
                        &mut self.block_dialogs.block_palette.favorites
                    };
                    list.retain(|f| !same_block_ref(f, &r));
                    self.persist_settings_if_changed();
                }
            }
            Tab::Libraries => {}
        }
        Task::none()
    }

    /// A press in the drawing ends any palette press; a release there with
    /// a block still pressed drops it at the cursor.
    pub(super) fn take_block_drop(&mut self) -> Option<Item> {
        self.block_dialogs.block_palette.pressed.take()
    }

    pub(super) fn drop_block(&mut self, item: Item) -> Task<Message> {
        let at = self.tabs[self.active_tab].last_cursor_world;
        self.palette_insert(item, Some(at))
    }

    /// Put `name` at the top of the Recent list (BLOCKMRULIST long).
    pub(crate) fn note_recent_block(&mut self, name: &str) {
        let (source, drawing) = match self
            .block_dialogs.block_palette
            .file_sources
            .get(&name.to_ascii_uppercase())
        {
            Some(path) => (path.clone(), true),
            None => (self.current_drawing_path(), false),
        };
        let entry = PaletteBlockRef {
            name: if drawing {
                file_stem(Path::new(&source))
            } else {
                name.to_string()
            },
            source,
            time: now_secs(),
            drawing,
        };
        let recent = &mut self.block_dialogs.block_palette.recent;
        recent.retain(|r| !(r.name.eq_ignore_ascii_case(&entry.name) && r.source == entry.source));
        recent.insert(0, entry);
        self.trim_recent_blocks();
        // Previews are built for rows on screen only; Recent shows this one
        // in other drawings too, so build it now.
        if !drawing {
            self.build_block_preview(name);
        }
    }

    pub(crate) fn trim_recent_blocks(&mut self) {
        self.block_dialogs.block_palette
            .recent
            .truncate(self.prefs.block_mru_list as usize);
    }

    /// Rebuild the Current Drawing list, and the previews kept for blocks
    /// of other drawings and for whole drawings.
    ///
    /// When the message being handled is known to have changed only some
    /// blocks ([`Self::note_block_changes`]), the others keep their
    /// previews; only those blocks and the blocks holding them (directly or
    /// nested) are drawn again.
    pub(crate) fn refresh_block_palette(&mut self) {
        let i = self.active_tab;
        let tab_id = self.tabs[i].id;
        let names = self.tabs[i].scene.custom_block_names();
        let doc = &self.tabs[i].scene.session.document;
        let changed = match std::mem::take(&mut self.block_dialogs.block_palette.change_hint) {
            ChangeHint::Blocks(tab, changed)
                if tab == tab_id && self.block_dialogs.block_palette.source_tab_id == Some(tab_id) =>
            {
                Some(with_holding_blocks(doc, changed))
            }
            _ => None,
        };
        let kept = |name: &str| {
            let changed = changed.as_ref()?;
            if changed.contains(&name.to_ascii_uppercase()) {
                return None;
            }
            self.block_dialogs.block_palette
                .current_entry(name)
                .map(|entry| std::rc::Rc::clone(&entry.preview))
        };
        let annotative = |name: &str| crate::scene::annotative::block_is_annotative(doc, name);
        let entries: Vec<BlockEntry> = names
            .iter()
            .map(|name| BlockEntry {
                // Worked out once shown (`ensure_block_previews`).
                preview: kept(name).unwrap_or_else(|| std::rc::Rc::new(BlockPreview::pending())),
                annotative: annotative(name),
                dynamic: false,
                name: name.clone(),
            })
            .collect();
        self.block_dialogs.block_palette.cached_names = names;
        self.block_dialogs.block_palette.source_tab_id = Some(tab_id);
        self.block_dialogs.block_palette.source_block_epoch = self.tabs[i].scene.epochs.block_epoch;
        let here = self.current_drawing_path();
        for entry in &entries {
            let key = format!("{here}|{}", entry.name.to_ascii_uppercase());
            self.block_dialogs.block_palette
                .ref_wires
                .insert(key, std::rc::Rc::clone(&entry.preview));
        }
        self.block_dialogs.block_palette.set_blocks(entries);
        // Recent / Favorites keep this drawing's blocks' previews for other
        // drawings, so theirs are worked out now rather than when shown.
        let listed: Vec<String> = self
            .block_dialogs.block_palette
            .recent
            .iter()
            .chain(&self.block_dialogs.block_palette.favorites)
            .filter(|r| !r.drawing && r.source == here)
            .map(|r| r.name.clone())
            .collect();
        for name in listed {
            self.build_block_preview(&name);
        }
        self.load_palette_drawing_thumbs();
    }

    /// Ask for the thumbnails of the drawings Recent / Favorites point at
    /// that are not read (or being read) yet.
    fn load_palette_drawing_thumbs(&mut self) {
        let drawings: Vec<String> = self
            .block_dialogs.block_palette
            .recent
            .iter()
            .chain(&self.block_dialogs.block_palette.favorites)
            .filter(|r| r.drawing && !self.block_dialogs.block_palette.file_thumbs.contains_key(&r.source))
            .map(|r| r.source.clone())
            .collect();
        for source in drawings {
            // Marked as asked for; the thumbnail arrives with
            // `BlockPaletteMsg::Thumbnails`.
            self.block_dialogs.block_palette
                .thumb_requests
                .push(PathBuf::from(&source));
            self.block_dialogs.block_palette.file_thumbs.insert(source, None);
        }
    }

    /// Thumbnails read in the background: put each on the library entry
    /// and the recent / favorite drawing it belongs to (a folder left
    /// meanwhile has no entry for it any more).
    fn apply_palette_thumbnails(
        &mut self,
        read: Vec<(PathBuf, Option<iced::widget::image::Handle>)>,
    ) {
        for (path, thumb) in read {
            let Some(thumb) = thumb else { continue };
            for entry in &mut self.block_dialogs.block_palette.library_entries {
                if entry.path == path {
                    entry.thumb = Some(thumb.clone());
                }
            }
            if let Some(slot) = self
                .block_dialogs.block_palette
                .file_thumbs
                .get_mut(path.to_string_lossy().as_ref())
            {
                *slot = Some(thumb);
            }
        }
    }

    /// Start reading the asked-for thumbnails in the background.
    pub(crate) fn palette_thumbnail_task(&mut self) -> Task<Message> {
        let paths = std::mem::take(&mut self.block_dialogs.block_palette.thumb_requests);
        if paths.is_empty() {
            return Task::none();
        }
        Task::run(read_thumbnails(paths), |read| {
            Message::BlockPalette(BlockPaletteMsg::Thumbnails(read))
        })
    }

    /// Work out the previews the palette is about to show that are still
    /// pending.
    pub(crate) fn ensure_block_previews(&mut self) {
        if !self.block_dialogs.block_palette.shown_previews_changed() {
            return;
        }
        for name in self.block_dialogs.block_palette.shown_preview_names() {
            self.build_block_preview(&name);
        }
    }

    /// Work out the previews the ribbon's block gallery is about to show
    /// that are still pending.
    pub(crate) fn ensure_gallery_previews(&mut self) {
        if !self.block_dialogs.block_palette.gallery_previews_changed() {
            return;
        }
        let scene = &self.tabs[self.active_tab].scene;
        for entry in self.block_dialogs.block_palette.gallery_shown().1 {
            entry
                .preview
                .fill_with(|| scene.block_preview_wires(&entry.name));
        }
    }

    /// Whether the ribbon's block gallery is open.
    pub(crate) fn block_gallery_open(&self) -> bool {
        self.ribbon.open_dropdown.as_deref().is_some_and(|id| {
            self.ribbon.list_name_in_cui(id) == crate::modules::insert::insert_block::GALLERY_ID
        }) && !self.tabs[self.active_tab].is_start
    }

    /// Work out block `name`'s preview if it is a block of the drawing whose
    /// preview is pending.
    fn build_block_preview(&mut self, name: &str) {
        let Some(entry) = self.block_dialogs.block_palette.current_entry(name) else {
            return;
        };
        let scene = &self.tabs[self.active_tab].scene;
        entry.preview.fill_with(|| scene.block_preview_wires(name));
    }

    /// Cheap per-update check: rebuild when the active drawing's definitions
    /// changed, even when their names happen to stay the same.
    pub(crate) fn refresh_block_palette_if_stale(&mut self) {
        if (self.panels_shown.show_block_palette || self.block_gallery_open()) && self.block_palette_stale() {
            self.refresh_block_palette();
        }
    }

    /// Tell the palette that the message being handled changed only the
    /// blocks `names` of the active drawing. `fresh` is whether the palette
    /// was up to date before the change ([`Self::block_palette_stale`]
    /// read before it); when it wasn't, the next refresh rebuilds
    /// everything as usual.
    pub(crate) fn note_block_changes<I>(&mut self, fresh: bool, names: I)
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let tab = self.tabs[self.active_tab].id;
        let hint = &mut self.block_dialogs.block_palette.change_hint;
        match hint {
            _ if !fresh => *hint = ChangeHint::Spoiled,
            ChangeHint::Spoiled => {}
            ChangeHint::Blocks(t, set) if *t == tab => {
                set.extend(names.into_iter().map(|n| n.as_ref().to_ascii_uppercase()));
            }
            ChangeHint::Blocks(..) => *hint = ChangeHint::Spoiled,
            ChangeHint::Unknown => {
                let set = names
                    .into_iter()
                    .map(|n| n.as_ref().to_ascii_uppercase())
                    .collect();
                *hint = ChangeHint::Blocks(tab, set);
            }
        }
    }

    /// Whether the palette's blocks were built for another drawing, or
    /// before the active drawing's block definitions last changed.
    pub(crate) fn block_palette_stale(&self) -> bool {
        let i = self.active_tab;
        self.block_dialogs.block_palette.source_tab_id != Some(self.tabs[i].id)
            || self.block_dialogs.block_palette.source_block_epoch != self.tabs[i].scene.epochs.block_epoch
    }

    /// What `-INSERT`'s name step knows about the drawing's blocks.
    pub(crate) fn block_catalog(&self) -> BlockCatalog {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let host = doc.header.insertion_units;
        let mut user = Vec::new();
        let mut unnamed = 0;
        let mut units = rustc_hash::FxHashMap::default();
        let mut insertion_points = rustc_hash::FxHashMap::default();
        for br in doc.block_records.iter() {
            if br.flags.is_xref
                || br.name.eq_ignore_ascii_case("*Model_Space")
                || br.name.to_ascii_uppercase().starts_with("*PAPER_SPACE")
            {
                continue;
            }
            if br.name.starts_with('*') {
                unnamed += 1;
                continue;
            }
            let factor = crate::app::properties::insert_unit_scale(host, br.units).unwrap_or(1.0);
            units.insert(
                br.name.to_ascii_uppercase(),
                format!(
                    "Units: {}   Conversion:{:>10}",
                    crate::app::properties::insunits_name(br.units),
                    crate::app::properties::format_unit_factor(factor)
                ),
            );
            user.push(br.name.clone());
            insertion_points.insert(
                br.name.to_ascii_uppercase(),
                (
                    crate::scene::render_graph::block_base_point(doc, &br.name),
                    crate::scene::block_grips::insertion_points(doc, br.handle),
                ),
            );
        }
        user.sort_by_key(|n| n.to_ascii_uppercase());
        let search_path = std::env::current_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        BlockCatalog {
            user,
            unnamed,
            units,
            search_path,
            drawing: self.tabs[self.active_tab].current_path.clone(),
            insertion_points,
        }
    }
}

/// The block records of `doc` whose contents the palette tracks for change
/// propagation (as `changed_block_names`): not model space, paper space or a
/// layout's, whose contents are the drawing itself and can be large. Unlike
/// `Scene::custom_block_names`, this keeps anonymous records, because a
/// generated record can hold a named one and so carries its changes.
fn palette_records(
    doc: &document::Document,
) -> impl Iterator<Item = &document::tables::BlockRecord> {
    use document::TableEntry;
    doc.block_records
        .iter()
        .filter(|br| !br.is_standard() && !br.is_layout())
}

/// `changed` (upper-cased block names) plus every block of `doc` holding one
/// of them, directly or through other blocks.
fn with_holding_blocks(
    doc: &document::Document,
    mut changed: std::collections::HashSet<String>,
) -> std::collections::HashSet<String> {
    let uses: Vec<(String, Vec<String>)> = palette_records(doc)
        .map(|br| {
            let used = doc
                .entities_in_block(&br.name)
                .filter_map(|e| match e {
                    document::EntityType::Insert(insert) => {
                        Some(insert.block_name.to_ascii_uppercase())
                    }
                    _ => None,
                })
                .collect();
            (br.name.to_ascii_uppercase(), used)
        })
        .collect();
    loop {
        let before = changed.len();
        for (name, used) in &uses {
            if !changed.contains(name) && used.iter().any(|u| changed.contains(u)) {
                changed.insert(name.clone());
            }
        }
        if changed.len() == before {
            return changed;
        }
    }
}

/// The blocks of `after` the palette lists whose record or contents differ
/// from `before`'s (new ones included).
pub(crate) fn changed_block_names(
    before: &document::Document,
    after: &document::Document,
) -> Vec<String> {
    palette_records(after)
        .filter(|br| {
            before.block_records.get(&br.name) != Some(*br)
                || !before
                    .entities_in_block(&br.name)
                    .eq(after.entities_in_block(&br.name))
        })
        .map(|br| br.name.clone())
        .collect()
}

/// Read the thumbnails of `paths` off the UI thread, a few at a time so they
/// show as they come (the web build has no threads and reads them at once).
pub(super) fn read_thumbnails(
    paths: Vec<PathBuf>,
) -> impl iced::futures::Stream<Item = Vec<(PathBuf, Option<iced::widget::image::Handle>)>> {
    const BATCH: usize = 8;
    let read = |paths: &[PathBuf]| -> Vec<_> {
        paths
            .iter()
            .map(|p| {
                let thumb = crate::io::thumbnail::read_handle(p).or_else(|| drawn_thumbnail(p));
                (p.clone(), thumb)
            })
            .collect()
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            for chunk in paths.chunks(BATCH) {
                if tx.unbounded_send(read(chunk)).is_err() {
                    return;
                }
            }
        });
        rx
    }
    #[cfg(target_arch = "wasm32")]
    {
        let all: Vec<_> = paths.chunks(BATCH).map(read).collect();
        iced::futures::stream::iter(all)
    }
}

/// A drawing without an embedded preview (a DXF, or a DWG saved without one)
/// shown by its model-space geometry, drawn the way block previews are.
fn drawn_thumbnail(path: &Path) -> Option<iced::widget::image::Handle> {
    const SIZE: usize = 128;
    let mut scene = crate::scene::Scene::new();
    scene.session.document = crate::io::load_file(path).ok()?;
    let bgra = crate::scene::wire_thumbnail_bgra(
        &scene.block_preview_wires("*Model_Space"),
        SIZE,
    )?;
    // Bottom-up BGRA rows to top-down RGBA.
    let rgba: Vec<u8> = bgra
        .chunks(SIZE)
        .rev()
        .flatten()
        .flat_map(|&[b, g, r, a]| [r, g, b, a])
        .collect();
    Some(iced::widget::image::Handle::from_rgba(
        SIZE as u32,
        SIZE as u32,
        rgba,
    ))
}

/// Whether two palette entries name the same block of the same source.
fn same_block_ref(a: &PaletteBlockRef, b: &PaletteBlockRef) -> bool {
    a.name.eq_ignore_ascii_case(&b.name) && a.source == b.source
}

#[cfg(test)]
mod typed_unit_tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::window::block_palette::{BlockPaletteMsg, OptionMsg};

    fn send(app: &mut OpenCADStudio, option: OptionMsg) {
        let _ = app.update(Message::BlockPalette(BlockPaletteMsg::Option(option)));
    }

    #[test]
    fn the_insert_options_read_scales_as_factors_and_the_angle_in_degrees() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        // A drawing that shows grads: the option angle is still degrees.
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session
            .document
            .header
            .angular_unit_format = 2;
        send(&mut app, OptionMsg::X("=3/2".into()));
        assert_eq!(app.block_dialogs.block_palette.options.x, 1.5);
        send(&mut app, OptionMsg::X("2m".into()));
        assert_eq!(
            app.block_dialogs.block_palette.options.x, 1.5,
            "a scale has no unit"
        );
        send(&mut app, OptionMsg::Angle("45".into()));
        assert_eq!(app.block_dialogs.block_palette.options.angle, 45.0);
        send(&mut app, OptionMsg::Angle("100g".into()));
        assert!((app.block_dialogs.block_palette.options.angle - 90.0).abs() < 1e-9);
    }
}
