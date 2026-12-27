//! What the title block windows write to the drawing and to the library. Each
//! action is one undo step.

use std::path::{Path, PathBuf};

use document::{Document, Handle};
use ocs_model::title_block::block;
#[cfg(not(target_arch = "wasm32"))]
use ocs_model::title_block::block::{Logo, LAYER};
use ocs_model::title_block::change::{add_revision, change, replaced, Change};
use ocs_model::title_block::layout::{layout, Layout};
#[cfg(not(target_arch = "wasm32"))]
use ocs_model::title_block::store::StoreError;
#[cfg(not(target_arch = "wasm32"))]
use ocs_model::title_block::Design;

use crate::app::OpenCADStudio;
use crate::scene::title_block::{TitlePlace, TitleSheet};
use crate::ui::window::title_block::place::{Origin, PlaceRequest};
use crate::ui::window::title_block::sheets::ValuesRequest;
use crate::ui::window::title_block::wizard::BuildRequest;
use crate::ui::window::title_block::{Block, Drawing};
use crate::{t, tf};

/// The name of the undo step of a change to the title blocks.
const UNDO: &str = "TITLEBLOCK";

/// What the windows show of `document`; the library is the caller's.
pub(super) fn drawing(scene: &crate::scene::Scene) -> Drawing {
    let document = &scene.session.document;
    let blocks = block::designs(document)
        .into_iter()
        .filter_map(|(name, design)| {
            let design = design.ok()?;
            Some(Block {
                logo: block::logo_of(document.entities_in_block(&name)),
                by_hand: block::edited_by_hand(document, &name, &design),
                name,
                design,
            })
        })
        .collect();
    let mut layouts = scene.layout_names();
    layouts.retain(|name| name != "Model");
    Drawing {
        blocks,
        sheets: scene.title_sheets(),
        loose: scene.loose_title_blocks(),
        block_names: document
            .block_records
            .iter()
            .map(|record| record.name.clone())
            .collect(),
        layouts: layouts
            .into_iter()
            .map(|name| {
                let page = scene.layout_page_mm(&name);
                (name, page)
            })
            .collect(),
        properties: document.summary_info.custom_properties.clone(),
        text_styles: document
            .text_styles
            .iter()
            .filter(|style| !style.name.is_empty() && !style.name.contains('|'))
            .map(|style| style.name.clone())
            .collect(),
        inches: scene.session.prefers_imperial_scales() == Some(true),
        library: None,
        files: Vec::new(),
    }
}

/// The names of the drawings in `folder`.
pub(super) fn library_files(folder: &Path) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let extension = path.extension().and_then(|own| own.to_str());
            extension.is_some_and(|own| own.eq_ignore_ascii_case("dwg")) && path.is_file()
        })
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_string()))
        .filter(|name| !name.starts_with('.'))
        .collect();
    files.sort_by_cached_key(|name| name.to_lowercase());
    files
}

#[cfg(not(target_arch = "wasm32"))]
fn library_path(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.dwg"))
}

/// Reads title block `name` of the library `folder`.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn read_library(folder: &Path, name: &str) -> Result<Block, String> {
    let document = crate::io::load_file(&library_path(folder, name))
        .map_err(|error| tf!("Cannot read \"{}\": {}", name, error).into_owned())?;
    let model = || document.entities_in_block("*Model_Space");
    match block::design_of(model()) {
        Some(Ok(design)) => Ok(Block {
            name: name.to_string(),
            design,
            logo: block::logo_of(model()),
            by_hand: false,
        }),
        Some(Err(StoreError::NewerVersion)) => {
            Err(tf!("\"{}\" was made with a newer version of the program.", name).into_owned())
        }
        Some(Err(_)) | None => {
            Err(tf!("\"{}\" was not made with the title block wizard.", name).into_owned())
        }
    }
}

/// Writes the title block to `folder` as a drawing. `source` gives its text
/// style.
#[cfg(not(target_arch = "wasm32"))]
fn write_library(
    source: &Document,
    folder: &Path,
    name: &str,
    design: &Design,
    logo: Option<&Logo>,
) -> Result<PathBuf, String> {
    let parts = layout(design).map_err(|error| error.message())?;
    let mut scratch = Document::new();
    if let Some(style) = source.text_styles.get(&design.text_style) {
        if !scratch.text_styles.contains(&style.name) {
            let mut style = style.clone();
            style.handle = scratch.allocate_handle();
            let _ = scratch.text_styles.add(style);
        }
    }
    let mut layer = document::tables::Layer::new(LAYER);
    layer.handle = scratch.allocate_handle();
    let _ = scratch.layers.add(layer);
    let entities = block::entities(&scratch, design, &parts, logo).map_err(|_| too_long())?;
    let base = document::types::Vector3::ZERO;
    crate::entities::doc_edit::define_block_raw_doc(&mut scratch, name, base, &entities);
    block::finish(&mut scratch, name, design, &parts);
    // Without units it comes into any drawing at the size it has.
    let file = crate::modules::insert::wblock::extract_block_to_doc(&scratch, name, 0)?;
    let path = library_path(folder, name);
    // A write that fails leaves the old file as it was.
    let part = folder.join(format!(".{name}.{}.dwg", std::process::id()));
    let written = crate::io::save_wblock_snapshot(file, &part, None)
        .and_then(|()| std::fs::rename(&part, &path).map_err(|error| error.to_string()));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&part);
        return Err(tf!("Cannot save \"{}\": {}", path.display(), error).into_owned());
    }
    Ok(path)
}

fn too_long() -> String {
    t!("The design has too many cells to be kept. Remove some.").into_owned()
}

/// What an action did.
#[derive(Debug, Default)]
pub(super) struct Done {
    pub lines: Vec<String>,
    /// The library file that was written.
    pub written: Option<PathBuf>,
}

/// Whether two paths are of one file on a system that ignores capitals.
#[cfg(not(target_arch = "wasm32"))]
fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

impl OpenCADStudio {
    fn title_writable(&self) -> Result<(), String> {
        if self.lifecycle.read_only {
            return Err(t!("Read-only session (--read-only): saving is disabled.").into_owned());
        }
        Ok(())
    }

    fn title_ready(&self, i: usize) -> Result<(), String> {
        self.title_writable()?;
        self.tabs[i].scene.title_block_barrier().map_or(Ok(()), Err)
    }

    /// Everything the screen shows of a change to the title blocks.
    fn title_done(&mut self, i: usize) {
        let scene = &mut self.tabs[i].scene;
        scene.epochs.camera_generation += 1;
        scene.bump_geometry();
        self.sync_layer_panel(i);
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

    /// Carries out Finish of the wizard.
    pub(super) fn title_block_build(
        &mut self,
        i: usize,
        request: &BuildRequest,
    ) -> Result<Done, String> {
        self.title_writable()?;
        layout(&request.design).map_err(|error| error.message())?;
        ocs_model::title_block::store::to_pieces(&request.design).map_err(|_| too_long())?;
        if request.to_drawing {
            self.title_ready(i)?;
        }
        let mut done = Done::default();
        // First: when it fails, the drawing has not changed.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(folder) = &request.library {
            let path = library_path(folder, &request.name);
            let open = self.tabs.iter().any(|tab| {
                let own = tab.current_path.as_ref();
                own.is_some_and(|own| same_path(own, &path))
            });
            if open {
                return Err(t!("Cannot write to the current drawing file.").into_owned());
            }
            let source = &self.tabs[i].scene.session.document;
            let logo = request.logo.as_ref();
            write_library(source, folder, &request.name, &request.design, logo)?;
            done.lines
                .push(tf!("Title block saved: {}", path.display()).into_owned());
            done.written = Some(path);
        }
        if request.to_drawing {
            self.push_undo_snapshot(i, UNDO);
            let logo = request.logo.as_ref();
            let long = if request.change {
                self.title_block_change(i, request, change)?
            } else {
                let scene = &mut self.tabs[i].scene;
                scene.write_title_block(&request.name, &request.design, logo)?;
                Vec::new()
            };
            self.title_done(i);
            done.lines
                .push(tf!("Title block \"{}\" is in the drawing.", request.name).into_owned());
            done.lines.extend(long);
        }
        Ok(done)
    }

    /// Makes the block of `request` again, and its sheets follow as `follow`
    /// says.
    fn title_block_change(
        &mut self,
        i: usize,
        request: &BuildRequest,
        follow: fn(&Layout, &Layout) -> Change,
    ) -> Result<Vec<String>, String> {
        let (name, design) = (request.name.as_str(), &request.design);
        let scene = &mut self.tabs[i].scene;
        let new = layout(design).map_err(|error| error.message())?;
        let old = title_parts(&scene.session.document, name);
        for (property, value) in &request.shared {
            block::set_property(&mut scene.session.document, property, value);
        }
        if let Some(old) = &old {
            scene.follow_title_change(name, &follow(old, &new), &new);
        }
        scene.write_title_block(name, design, request.logo.as_ref())?;
        self.attsync_block_with(i, name, false);
        let scene = &mut self.tabs[i].scene;
        let sheets: Vec<Handle> = scene
            .title_sheets()
            .into_iter()
            .filter(|sheet| block::same_block(&sheet.block, name))
            .map(|sheet| sheet.insert)
            .collect();
        scene.refresh_title_fields(&sheets);
        let scaled: Vec<(Handle, &Layout)> = sheets.iter().map(|own| (*own, &new)).collect();
        scene.refresh_title_scales(&scaled);
        Ok(self.fit_title_sheets(i))
    }

    /// Makes long values narrower, and tells which still do not fit.
    fn fit_title_sheets(&mut self, i: usize) -> Vec<String> {
        let scene = &mut self.tabs[i].scene;
        let mut lines = Vec::new();
        for sheet in scene.title_sheets() {
            let Some(parts) = title_parts(&scene.session.document, &sheet.block) else {
                continue;
            };
            for prompt in scene.fit_title_values(sheet.insert, &parts) {
                lines.push(
                    tf!("{}: \"{}\" is too long for its cell.", sheet.layout, prompt).into_owned(),
                );
            }
        }
        lines
    }

    /// Puts a title block on a sheet and fills it in.
    pub(super) fn title_block_place(
        &mut self,
        i: usize,
        request: &PlaceRequest,
    ) -> Result<Done, String> {
        self.title_ready(i)?;
        let document = &self.tabs[i].scene.session.document;
        let (name, design) = match &request.from {
            Origin::Drawing(name) => {
                let design = block::design_of(document.entities_in_block(name));
                let Some(Ok(design)) = design else {
                    return Err(tf!("\"{}\" is not a title block.", name).into_owned());
                };
                (name.clone(), design)
            }
            Origin::New(name, block) => (name.clone(), block.design.clone()),
            Origin::Update(request) => (request.name.clone(), request.design.clone()),
        };
        layout(&design).map_err(|error| error.message())?;
        self.push_undo_snapshot(i, UNDO);
        match &request.from {
            Origin::Drawing(_) => {}
            Origin::New(name, block) => {
                let scene = &mut self.tabs[i].scene;
                scene.write_title_block(name, &design, block.logo.as_ref())?;
            }
            Origin::Update(request) => {
                self.title_block_change(i, request, replaced)?;
            }
        }
        let scene = &mut self.tabs[i].scene;
        for (property, value) in &request.shared {
            block::set_property(&mut scene.session.document, property, value);
        }
        let place = TitlePlace {
            layout: &request.layout,
            new: request.new,
            page: request.page,
            block: &name,
            values: &request.values,
        };
        scene.place_title_block(&place, &design)?;
        scene.update_summary_field_hosts();
        let mut lines = self.fit_title_sheets(i);
        self.title_done(i);
        lines.insert(
            0,
            tf!(
                "Title block \"{}\" is on sheet \"{}\".",
                name,
                request.layout
            )
            .into_owned(),
        );
        Ok(Done {
            lines,
            written: None,
        })
    }

    /// Writes shared values and the values of sheets.
    pub(super) fn title_block_values(
        &mut self,
        i: usize,
        request: &ValuesRequest,
    ) -> Result<Vec<String>, String> {
        self.title_ready(i)?;
        self.push_undo_snapshot(i, UNDO);
        let scene = &mut self.tabs[i].scene;
        for (property, value) in &request.shared {
            block::set_property(&mut scene.session.document, property, value);
        }
        if !request.shared.is_empty() {
            scene.update_summary_field_hosts();
        }
        for (insert, values) in &request.sheets {
            scene.set_title_values(*insert, values);
        }
        let lines = self.fit_title_sheets(i);
        self.title_done(i);
        Ok(lines)
    }

    /// Adds a revision to the title blocks `inserts`.
    pub(super) fn title_block_revise(
        &mut self,
        i: usize,
        inserts: &[Handle],
        revision: &[String; 4],
    ) -> Result<Vec<String>, String> {
        self.title_ready(i)?;
        self.push_undo_snapshot(i, UNDO);
        let scene = &mut self.tabs[i].scene;
        for sheet in scene.title_sheets() {
            let document = &scene.session.document;
            let design = block::design_of(document.entities_in_block(&sheet.block));
            if let (true, Some(Ok(design))) = (inserts.contains(&sheet.insert), design) {
                let values = add_revision(&sheet.values, design.revision_rows(), revision);
                scene.set_title_values(sheet.insert, &values);
            }
        }
        let lines = self.fit_title_sheets(i);
        self.title_done(i);
        Ok(lines)
    }

    /// Makes the sheets that show a wrong scale show the right one.
    pub(super) fn title_block_scales(&mut self, i: usize) -> Result<usize, String> {
        self.title_ready(i)?;
        let scene = &self.tabs[i].scene;
        let wrong: Vec<(TitleSheet, Layout)> = scene
            .title_sheets()
            .into_iter()
            .filter_map(|sheet| {
                let parts = title_parts(&scene.session.document, &sheet.block)?;
                sheet.wrong_scale(&parts)?;
                Some((sheet, parts))
            })
            .collect();
        if wrong.is_empty() {
            return Ok(0);
        }
        self.push_undo_snapshot(i, UNDO);
        let scene = &mut self.tabs[i].scene;
        let sheets: Vec<(Handle, &Layout)> = wrong
            .iter()
            .map(|(sheet, parts)| (sheet.insert, parts))
            .collect();
        scene.refresh_title_scales(&sheets);
        for (insert, parts) in sheets {
            scene.fit_title_values(insert, parts);
        }
        self.title_done(i);
        Ok(wrong.len())
    }
}

/// The parts of the title block `name` as `document` has it.
fn title_parts(document: &Document, name: &str) -> Option<Layout> {
    layout(&block::design_of(document.entities_in_block(name))?.ok()?).ok()
}
