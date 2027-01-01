//! Sheet sets: SHEETSET / SHEETSETHIDE / NEWSHEETSET / OPENSHEETSET, the
//! SSM* / SS* system variables, the Sheet Set Manager palette and its
//! dialogs, the drawing's sheet link written on save and located on open.

use crate::app::server_prompt::Subject;
use crate::app::{Message, OpenCADStudio};
use crate::ui::window::sheet_set::{
    BlockList, Category, FieldId, Form, FormKind, FoundLayout, ImportRead, ImportRow, MenuAction,
    NewSheetWrite, Properties, RowKey, SelectBlock, SheetSetMsg, SsDialog, TemplatePick, Wizard,
};
use document::entities::Entity as _;
use document::sheet_set::{
    self as ss, ComponentKind, LayoutReference, SheetSetData, SheetSetDatabase,
};
use iced::Task;
use std::path::{Path, PathBuf};
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::FileOpenMsg;

mod commands;
mod dialogs;
mod placing;
#[cfg(test)]
mod place_view_read_tests;
mod properties;

use dialogs::{browse_block_drawing, browse_import_drawings, browse_sheet_template};
#[cfg(not(target_arch = "wasm32"))]
use dialogs::{pick_drawing, pick_folder};
use placing::read_reference;
use properties::{apply_block_list, write_properties};
pub(in crate::app) use properties::build_properties;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["SSFOUND", "SSLOCATE", "SSMAUTOOPEN", "SSMPOLLTIME", "SSMSHEETSTATUS", "SSMSTATE"]));

/// The variables this family answers for.
pub(super) const SHEET_SET_SYSVARS: &[&str] = &[
    "SSMAUTOOPEN",
    "SSLOCATE",
    "SSMPOLLTIME",
    "SSMSHEETSTATUS",
    "SSMSTATE",
    "SSFOUND",
];

/// Paper-space layouts of a drawing in tab order: name and handle (hex).
fn paper_layouts(doc: &document::Document) -> Vec<(String, String)> {
    let mut layouts: Vec<(i16, String, String)> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            document::objects::ObjectType::Layout(l) if !l.name.eq_ignore_ascii_case("Model") => {
                Some((
                    l.tab_order,
                    l.name.clone(),
                    format!("{:X}", l.handle.value()),
                ))
            }
            _ => None,
        })
        .collect();
    layouts.sort();
    layouts.into_iter().map(|(_, n, h)| (n, h)).collect()
}

/// UTC now as the reference stamps `UpdateTime`: `yyyy/MM/dd HH:mm:ss.fff`.
fn utc_stamp() -> String {
    let ms = iced::time::SystemTime::now()
        .duration_since(iced::time::SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Civil date from days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}/{m:02}/{d:02} {:02}:{:02}:{:02}.{:03}",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

fn folder_of(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// `.dst` access: native only (a browser has no file paths to read or write).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_set(path: &str) -> Result<SheetSetDatabase, String> {
    SheetSetDatabase::read(path).map_err(|e| e.to_string())
}

/// The servers that the files of a sheet set are on and that are not allowed.
fn servers_of_set(set: &SheetSetDatabase) -> Vec<String> {
    fn look(element: &ss::Element, found: &mut Vec<String>) {
        let names_a_file = element
            .attr("propname")
            .is_some_and(|name| name.ends_with("FileName"));
        if names_a_file && !crate::servers::allowed(&element.text) {
            found.extend(crate::servers::server_of(&element.text));
        }
        for child in &element.children {
            look(child, found);
        }
    }
    let mut found = Vec::new();
    look(&set.root, &mut found);
    found.sort();
    found.dedup();
    found
}

/// [`servers_of_set`] for the set in the file at `path`.
pub(in crate::app) fn servers_of_set_file(path: &Path) -> Vec<String> {
    read_set(&path.to_string_lossy()).map_or_else(|_| Vec::new(), |set| servers_of_set(&set))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn read_set(_path: &str) -> Result<SheetSetDatabase, String> {
    Err(crate::t!("Not available").into_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn write_set(db: &mut SheetSetDatabase, path: &str) -> Result<(), String> {
    // Another session may have saved the set since this copy was read
    // (a shared folder): refuse rather than overwrite its change (#4913).
    if db.path.as_deref() == Some(path) {
        if let Ok(on_disk) = SheetSetDatabase::read(path) {
            if on_disk.root.prop("DbFingerPrint") != db.root.prop("DbFingerPrint") {
                return Err(crate::t!(
                    "The sheet set was changed by another session, so this change was not written. The set shows that session's change now; make yours again."
                )
                .into_owned());
            }
        }
    }
    // Write beside it and rename over it, so a reader sees the old file or
    // the new one, never half of one.
    let temp = format!("{path}.{}.tmp", std::process::id());
    let written = db
        .write(&temp)
        .and_then(|()| std::fs::rename(&temp, path).map_err(Into::into))
        .map_err(|e| e.to_string());
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    db.path = Some(path.to_string());
    written
}

#[cfg(target_arch = "wasm32")]
fn write_set(_db: &mut SheetSetDatabase, _path: &str) -> Result<(), String> {
    Err(crate::t!("Not available").into_owned())
}

/// The `Database("…").SheetSet("…").Component("…").` prefix of a navigation field.
fn component_prefix(db: &SheetSetDatabase, id: &str) -> String {
    format!(
        "Database(\"{}\").SheetSet(\"{}\").Component(\"{id}\").",
        ss::native_path(db.path.as_deref().unwrap_or("")),
        db.sheet_set().id()
    )
}

/// Whether new sheets of `component` prompt for their template: its own
/// "Prompt for template", else the nearest parent's.
fn prompts_for_template(db: &SheetSetDatabase, component: &str) -> bool {
    let mut id = component.to_string();
    for _ in 0..32 {
        let Some(el) = db.find(&id) else { return false };
        if let Some(v) = el.prop("PromptForDwt") {
            return !matches!(v.trim(), "" | "0");
        }
        match db.parent_of(&id) {
            Some(p) => id = p.id().to_string(),
            None => return false,
        }
    }
    false
}

/// A drawing's paper-space layouts and sheet link, for Import (run on a
/// worker thread).
fn read_import(path: &Path) -> ImportRead {
    let doc = crate::io::load_file(path).map_err(|e| e.to_string())?;
    Ok((paper_layouts(&doc), doc.sheet_set_data()))
}

/// Read the drawings picked for Import off the UI thread.
fn read_imports(paths: Vec<PathBuf>, new_form: bool) -> Task<Message> {
    crate::app::update::background_task(
        crate::t!("Import Layout as Sheet"),
        move || {
            paths
                .into_iter()
                .map(|p| {
                    let read = read_import(&p);
                    (p, read)
                })
                .collect()
        },
        move |read| Message::SheetSet(SheetSetMsg::ImportRead(new_form, read)),
    )
}

/// The layouts of a drawing that can become sheets, each with the sheet set
/// it already belongs to: the drawing's sheet link, or this set.
fn import_rows(
    path: &Path,
    layouts: Vec<(String, String)>,
    link: Option<&SheetSetData>,
    db: &SheetSetDatabase,
) -> Vec<ImportRow> {
    let drawing = path.to_string_lossy().to_string();
    layouts
        .into_iter()
        .map(|(layout, handle)| {
            let mine = db.sheet_for(&drawing, Some(&layout)).is_some_and(|s| {
                s.named("Layout")
                    .and_then(|r| r.prop("Name"))
                    .is_some_and(|n| n.eq_ignore_ascii_case(&layout))
            });
            // A layout of this set is taken; one the drawing's sheet link
            // names for another set is only warned about (still importable).
            let warn = !mine
                && link.is_some_and(|l| {
                    l.layout_name.eq_ignore_ascii_case(&layout)
                        && !l.sheet_set_file_name.is_empty()
                        && db
                            .path
                            .as_deref()
                            .is_none_or(|p| ss::path_key(p) != ss::path_key(&l.sheet_set_file_name))
                });
            ImportRow {
                drawing: drawing.clone(),
                layout,
                handle,
                on: !mine,
                taken: mine,
                warn,
            }
        })
        .collect()
}

/// The layouts of the drawings in a wizard folder (run on a worker thread).
fn scan_folder(path: &Path) -> Vec<FoundLayout> {
    let folder = path.to_string_lossy().to_string();
    let mut files: Vec<PathBuf> = std::fs::read_dir(path)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dwg")))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut found = Vec::new();
    for file in files {
        let Ok(doc) = crate::io::load_file(&file) else {
            continue;
        };
        for (layout, handle) in paper_layouts(&doc) {
            found.push(FoundLayout {
                folder: folder.clone(),
                file: file.to_string_lossy().to_string(),
                layout,
                handle,
                on: true,
            });
        }
    }
    found
}

/// `work` on a worker, with a panic in it as its error ("`context` failed:
/// ..."), so that a form whose drawing is written comes back with it.
fn caught<T>(context: &str, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|payload| {
            let detail = crate::app::update::panic_detail(payload);
            Err(crate::tf!("{context} failed: {detail}").into_owned())
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = context;
        work()
    }
}

/// Writes a New Sheet drawing; its layout handle, or why not.
type SheetWriter = fn(&NewSheetWrite) -> Result<String, String>;

/// Write a New Sheet drawing: layout `template` of its drawing (a new
/// drawing's first layout when there is none, or it cannot be read), alone
/// and renamed, with the sheet link; its layout handle (run on a worker
/// thread).
fn write_new_sheet(w: &NewSheetWrite) -> Result<String, String> {
    let mut scene = crate::scene::Scene::new();
    let source_layout = match w.template.as_ref().and_then(|(file, name)| {
        crate::io::load_file(Path::new(file))
            .ok()
            .map(|d| (d, name.clone()))
    }) {
        Some((mut doc, name)) => {
            // The template keeps its identity; the sheet made from it is new.
            doc.header.fingerprint_guid = crate::scene::block_authoring::new_guid();
            doc.header.code_page = crate::sys::new_drawing_code_page();
            scene.session.document = doc;
            name
        }
        None => {
            scene.populate_new_drawing_defaults();
            paper_layouts(&scene.session.document)
                .into_iter()
                .next()
                .map(|(n, _)| n)
                .unwrap_or_else(|| "Layout1".into())
        }
    };
    for (name, _) in paper_layouts(&scene.session.document) {
        if !name.eq_ignore_ascii_case(&source_layout) {
            scene.delete_layout(&name);
        }
    }
    scene.rename_layout(&source_layout, &w.layout_name);
    let handle = paper_layouts(&scene.session.document)
        .into_iter()
        .find(|(n, _)| *n == w.layout_name)
        .map(|(_, h)| h)
        .unwrap_or_default();
    scene.session.document.set_sheet_set_data(&SheetSetData {
        layout_handle: handle.to_lowercase(),
        layout_name: w.layout_name.clone(),
        sheet_dwg_name: w.file.clone(),
        sheet_set_file_name: ss::native_path(&w.dst),
        sheet_set_version: w.version,
        update_count: 1,
        update_time: utc_stamp(),
    });
    crate::entities::field::stamp_save_dates(&mut scene.session.document);
    crate::io::save(&scene.session.document, &w.path).map_err(|e| format!("{}: {e}", w.file))?;
    Ok(handle)
}

/// Renames a layout in a closed drawing and saves it (path, layout, new
/// name, `.bak` first).
type RenameWriter = fn(&Path, &str, &str, bool) -> Result<(), String>;

/// Rename layout `from` to `to` in the closed drawing at `path`, and its
/// sheet link, and save it back whole; its previous file is kept as `.bak`
/// when `backup`, as a save over it does (run on a worker thread).
fn write_renamed_layout(path: &Path, from: &str, to: &str, backup: bool) -> Result<(), String> {
    let mut scene = crate::scene::Scene::new();
    scene.session.document = crate::io::load_file(path).map_err(|e| e.to_string())?;
    scene.rename_layout(from, to);
    if let Some(mut link) = scene.session.document.sheet_set_data() {
        link.layout_name = to.to_string();
        scene.session.document.set_sheet_set_data(&link);
    }
    if backup {
        crate::io::write_backup(path);
    }
    crate::io::save(&scene.session.document, path).map_err(|e| e.to_string())
}

/// Rename & Renumber: layout and file names follow the options.
fn view_form(db: &SheetSetDatabase, set: usize, id: &str) -> Form {
    let el = db.find(id);
    Form {
        kind: FormKind::RenameView,
        set,
        component: id.to_string(),
        number: el.and_then(|e| e.prop("Number")).unwrap_or("").to_string(),
        title: el.and_then(|e| e.prop("Title")).unwrap_or("").to_string(),
        ..Form::default()
    }
}

fn rename_form(db: &SheetSetDatabase, set: usize, id: &str) -> Form {
    let el = db.find(id);
    let reference = db.layout_reference(id, "Layout").unwrap_or_default();
    let file = Path::new(&reference.file_name);
    Form {
        kind: FormKind::Rename,
        set,
        component: id.to_string(),
        number: el.and_then(|e| e.prop("Number")).unwrap_or("").to_string(),
        title: el.and_then(|e| e.prop("Title")).unwrap_or("").to_string(),
        layout_name: reference.name.clone(),
        file_name: file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        folder: file
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        ..Form::default()
    }
}

/// Template of a component for new sheets: its own `DefDwtLayout`, else
/// the nearest parent's.
fn template_of(db: &SheetSetDatabase, component: &str) -> Option<LayoutReference> {
    let mut id = component.to_string();
    for _ in 0..32 {
        if let Some(t) = db.layout_reference(&id, "DefDwtLayout") {
            return Some(t);
        }
        id = db.parent_of(&id)?.id().to_string();
    }
    None
}

/// New sheet folder of a component: its `NewSheetLocation`, else the
/// nearest parent's, else the `.dst` folder.
fn sheet_folder_of(db: &SheetSetDatabase, component: &str) -> String {
    let mut id = component.to_string();
    for _ in 0..32 {
        if let Some(f) = db
            .file_reference(&id, "NewSheetLocation")
            .filter(|f| !f.is_empty())
        {
            return f;
        }
        match db.parent_of(&id) {
            Some(p) => id = p.id().to_string(),
            None => break,
        }
    }
    db.path.as_deref().map(folder_of).unwrap_or_default()
}

impl OpenCADStudio {
    /// The sheet set variables, also behind `SETVAR`.
    fn dispatch_sheet_set_vars(&mut self, cmd: &str, _i: usize) -> Option<Task<Message>> {
        let cmd = cmd.trim();
        let rest = match cmd.get(..7) {
            Some(prefix) if prefix.eq_ignore_ascii_case("SETVAR ") => cmd[7..].trim(),
            _ => cmd,
        };
        let mut parts = rest.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").to_ascii_uppercase();
        if !SHEET_SET_SYSVARS.contains(&name.as_str()) {
            return None;
        }
        let value = parts.next().map(str::trim).filter(|v| !v.is_empty());
        let s = &mut self.sheet_sets.sheet_set.settings;
        match name.as_str() {
            "SSMSTATE" => {
                let v = u8::from(self.sheet_sets.sheet_set.show);
                self.command_line
                    .push_output(&format!("SSMSTATE = {v} ({})", crate::t!("Read-only")));
            }
            "SSFOUND" => {
                let v = self.sheet_sets.sheet_set.found.clone();
                self.command_line
                    .push_output(&format!("SSFOUND = \"{v}\" ({})", crate::t!("Read-only")));
            }
            _ => {
                let (current, min, max) = match name.as_str() {
                    "SSMAUTOOPEN" => (i32::from(s.auto_open), 0, 1),
                    "SSLOCATE" => (i32::from(s.locate), 0, 1),
                    "SSMPOLLTIME" => (i32::from(s.poll_time), 20, 600),
                    _ => (i32::from(s.sheet_status), 0, 2),
                };
                let ask = |app: &mut Self, name: String| {
                    app.command_line
                        .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
                    app.pending.pending_setvar = Some(name);
                };
                match value {
                    None => ask(self, name),
                    Some(v) => match v.parse::<i32>() {
                        Ok(n) if !(min..=max).contains(&n) => {
                            self.command_line.push_rejection(&if max == 1 {
                                crate::t!("Requires 0 or 1").into_owned()
                            } else {
                                crate::tf!("Requires an integer between {min} and {max}.")
                                    .into_owned()
                            });
                            ask(self, name);
                        }
                        Err(_) => {
                            self.command_line.push_rejection(&crate::tf!(
                                "Requires an integer between {min} and {max}."
                            ));
                            ask(self, name);
                        }
                        Ok(n) => {
                            let s = &mut self.sheet_sets.sheet_set.settings;
                            match name.as_str() {
                                "SSMAUTOOPEN" => s.auto_open = n as u8,
                                "SSLOCATE" => s.locate = n as u8,
                                "SSMPOLLTIME" => s.poll_time = n as u16,
                                _ => s.sheet_status = n as u8,
                            }
                            self.persist_settings_if_changed();
                        }
                    },
                }
            }
        }
        Some(Task::none())
    }

    /// Show or hide the palette (docked on the right like the other
    /// managers).
    pub(in crate::app) fn show_sheet_set_manager(&mut self, on: bool) {
        let id = crate::ui::dock::PanelId::SheetSetManager;
        self.sheet_sets.sheet_set.show = on;
        self.ribbon.set_sheet_set(on);
        if on {
            self.dock_open_at_default(id);
        } else {
            self.dock_unpeek(id);
        }
    }

    /// Publish the open sets to the field engine and redraw every field.
    fn sheet_sets_changed(&mut self) {
        crate::entities::field::set_sheet_sets(self.sheet_sets.sheet_set.sets.clone());
        self.sheet_sets.sheet_set.refresh_locations();
        if self.sheet_sets.sheet_set.settings.sheet_status >= 1 {
            self.sheet_sets.sheet_set.refresh_sheet_status();
        } else {
            self.sheet_sets.sheet_set.status.clear();
        }
        for tab in &mut self.tabs {
            if refresh_sheet_fields(&mut tab.scene) {
                tab.dirty = true;
            }
        }
    }

    /// Reads the set in the file at `path`. `None` when it names a server that
    /// is not allowed: then a question follows, and the caller keeps what it
    /// has. An open set stays in the list, because dialogs hold its index.
    fn read_set_or_ask(&mut self, path: &str) -> Result<Option<SheetSetDatabase>, String> {
        let set = read_set(path)?;
        let names = servers_of_set(&set).join(", ");
        if names.is_empty() {
            return Ok(Some(set));
        }
        if self.nobody_answers() {
            return Err(
                crate::tf!("Files on {names} were not loaded: the server is not allowed.")
                    .into_owned(),
            );
        }
        self.check_servers_of(Subject::SheetSet(PathBuf::from(path)));
        Ok(None)
    }

    /// After Allow: opens the set, or reads it again when it is open.
    pub(in crate::app) fn use_allowed_sheet_set(&mut self, path: &Path) -> Result<(), String> {
        let Some(k) = self.open_set_index(path) else {
            return self.open_sheet_set(path, true);
        };
        if let Some(fresh) = self.read_set_or_ask(&path.to_string_lossy())? {
            self.sheet_sets.sheet_set.sets[k] = fresh;
            self.sheet_sets_changed();
        }
        Ok(())
    }

    fn open_set_index(&self, path: &Path) -> Option<usize> {
        let key = ss::path_key(&path.to_string_lossy());
        let sets = &self.sheet_sets.sheet_set.sets;
        sets.iter()
            .position(|db| db.path.as_deref().is_some_and(|p| ss::path_key(p) == key))
    }

    /// Open (or bring forward) the sheet set in `path`.
    pub(in crate::app) fn open_sheet_set(&mut self, path: &Path, show: bool) -> Result<(), String> {
        if let Some(k) = self.open_set_index(path) {
            self.sheet_sets.sheet_set.current = Some(k);
        } else {
            let Some(db) = self.read_set_or_ask(&path.to_string_lossy())? else {
                return Ok(());
            };
            self.sheet_sets.sheet_set.sets.push(db);
            self.sheet_sets.sheet_set.current = Some(self.sheet_sets.sheet_set.sets.len() - 1);
        }
        if show {
            self.show_sheet_set_manager(true);
        }
        self.sheet_sets_changed();
        Ok(())
    }

    /// Reload every open set whose `.dst` was changed by someone else.
    fn poll_sheet_sets(&mut self) {
        let mut changed = false;
        for k in 0..self.sheet_sets.sheet_set.sets.len() {
            let Some(path) = self.sheet_sets.sheet_set.sets[k].path.clone() else {
                continue;
            };
            let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
                continue;
            };
            let key = ss::path_key(&path);
            let seen = &mut self.sheet_sets.sheet_set.seen;
            match seen.get(&key) {
                Some(&t) if t == modified => continue,
                None => {
                    seen.insert(key, modified);
                    continue;
                }
                Some(_) => {}
            }
            // Only a read that succeeds counts the change as seen: a file
            // caught mid-write is read again on the next poll (#4913).
            if let Ok(fresh) = self.read_set_or_ask(&path) {
                let manager = &mut self.sheet_sets.sheet_set;
                manager.seen.insert(key, modified);
                if let Some(fresh) = fresh.filter(|fresh| fresh.root != manager.sets[k].root) {
                    manager.sets[k] = fresh;
                    changed = true;
                }
            }
        }
        if changed {
            self.sheet_sets_changed();
        }
    }

    /// Write the current set back to its `.dst`.
    fn save_current_sheet_set(&mut self) {
        let Some(db) = self.sheet_sets.sheet_set.db_mut() else {
            return;
        };
        let Some(path) = db.path.clone() else {
            return;
        };
        if let Err(e) = write_set(db, &path) {
            self.command_line.push_error(&format!("{path}: {e}"));
            // What is on disk is the set now; show it, not the refused copy.
            if let Ok(Some(fresh)) = self.read_set_or_ask(&path) {
                if let Some(db) = self.sheet_sets.sheet_set.db_mut() {
                    *db = fresh;
                }
            }
        }
        self.sheet_sets_changed();
    }

    fn open_new_sheet_set_wizard(&mut self) {
        let mut n = 1;
        let folder = dirs_next_documents();
        let name = loop {
            let name = format!("New Sheet Set ({n})");
            if !Path::new(&folder).join(format!("{name}.dst")).exists() {
                break name;
            }
            n += 1;
        };
        let draft = SheetSetDatabase::new(&name, "");
        self.sheet_sets.sheet_set.dialog = Some(SsDialog::Wizard(Wizard {
            step: 0,
            existing: false,
            name,
            description: String::new(),
            folder,
            hierarchy: false,
            folders: Vec::new(),
            layouts: Vec::new(),
            draft,
            error: None,
        }));
        self.active_modal = Some(crate::app::ModalKind::SheetSet);
    }

    /// Resolve a palette / automation target: a component id, a sheet
    /// number or title, a subset name, or `set`.
    pub(in crate::app) fn sheet_set_target(&self, spec: &str) -> Option<String> {
        let db = self.sheet_sets.sheet_set.db()?;
        if spec.eq_ignore_ascii_case("set") {
            return Some(db.sheet_set().id().to_string());
        }
        if db.find(spec).is_some() {
            return Some(spec.to_string());
        }
        fn go(el: &ss::Element, spec: &str) -> Option<String> {
            for c in &el.children {
                match ComponentKind::of(c) {
                    Some(ComponentKind::Sheet)
                        if c.prop("Number") == Some(spec)
                            || c.prop("Title") == Some(spec)
                            || ss::number_and_title(c) == spec =>
                    {
                        return Some(c.id().to_string())
                    }
                    Some(ComponentKind::Subset) => {
                        if c.prop("Name") == Some(spec) {
                            return Some(c.id().to_string());
                        }
                        if let Some(id) = go(c, spec) {
                            return Some(id);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        go(db.sheet_set(), spec)
    }

    fn component_kind(&self, id: &str) -> Option<ComponentKind> {
        ComponentKind::of(self.sheet_sets.sheet_set.db()?.find(id)?)
    }

    pub(in crate::app) fn on_sheet_set(&mut self, m: SheetSetMsg) -> Task<Message> {
        // The user picked or typed these paths.
        if let SheetSetMsg::OpenPicked(Some(path))
        | SheetSetMsg::ImportPicked(Some(path))
        | SheetSetMsg::TemplatePicked(Some(path))
        | SheetSetMsg::FolderPicked(_, Some(path)) = &m
        {
            crate::servers::allow_chosen(path);
        }
        match m {
            SheetSetMsg::PickSet(Some(k)) => {
                if k < self.sheet_sets.sheet_set.sets.len() {
                    self.sheet_sets.sheet_set.current = Some(k);
                    self.sheet_sets_changed();
                }
            }
            SheetSetMsg::PickSet(None) => return self.dispatch_command("OPENSHEETSET"),
            SheetSetMsg::Tab(t) => self.sheet_sets.sheet_set.tab = t,
            SheetSetMsg::Expand(id) => {
                if !self.sheet_sets.sheet_set.collapsed.remove(&id) {
                    self.sheet_sets.sheet_set.collapsed.insert(id);
                }
            }
            SheetSetMsg::Select(id) => {
                self.sheet_sets.sheet_set.selected = Some(id);
                self.sheet_sets.sheet_set.list_keys.active = true;
            }
            SheetSetMsg::ListScrolled(view) => self.sheet_sets.sheet_set.list_keys.view = Some(view),
            SheetSetMsg::Activate(id) => return self.activate_component(id),
            SheetSetMsg::Poll => self.poll_sheet_set_manager(),
            SheetSetMsg::BrowseDrawings => return browse_import_drawings(),
            SheetSetMsg::ImportAdd(paths) if !paths.is_empty() => return read_imports(paths, false),
            SheetSetMsg::ImportAdd(_) => {}
            SheetSetMsg::ImportRead(new_form, read) => self.import_read(new_form, read),
            SheetSetMsg::FolderScanned(path, found) => self.folder_scanned(path, found),
            SheetSetMsg::DrawingRead(path, read, then) => match read.0 {
                Ok((modified, doc)) => {
                    self.sheet_sets.sheet_set.drawings.insert(&path, modified, doc);
                    return self.on_sheet_set(*then);
                }
                Err(e) => self.command_line.push_error(&format!("{path}: {e}")),
            },
            SheetSetMsg::Previous => return self.rename_step(false),
            SheetSetMsg::Next => return self.rename_step(true),
            SheetSetMsg::SheetWritten(f, write, written) => {
                return self.finish_new_sheet(*f, *write, written)
            }
            SheetSetMsg::RenameWritten(f, step, written) => match written {
                Ok(()) => return self.apply_rename(*f, step, true, write_renamed_layout),
                Err(e) => return self.form_error(*f, e),
            },
            SheetSetMsg::ViewsByCategory(v) => self.sheet_sets.sheet_set.by_category = v,
            SheetSetMsg::NewCategory => self.open_category(None),
            SheetSetMsg::CategoryProperties(id) => self.open_category(Some(id)),
            SheetSetMsg::CategoryRemove(id) => self.remove_component(id),
            SheetSetMsg::AddBlocks => self.open_category_blocks(),
            SheetSetMsg::BlocksPicked(_) | SheetSetMsg::LocationPicked(None) => {}
            SheetSetMsg::Submenu(key) => self.sheet_sets.sheet_set.submenu = key,
            SheetSetMsg::BlockListSelect(k) => return self.block_list_select(k),
            SheetSetMsg::BlockListDelete => self.block_list_delete(),
            SheetSetMsg::BlockListAdd => self.block_list_add(),
            SheetSetMsg::EditCallouts => self.edit_set_blocks(false),
            SheetSetMsg::EditLabelBlock => self.edit_set_blocks(true),
            SheetSetMsg::SelectBlockBrowse => return browse_block_drawing(),
            SheetSetMsg::SelectBlockPicked(None) => {}
            SheetSetMsg::SelectBlockPicked(Some(path)) => return self.select_block_file(path),
            SheetSetMsg::SelectBlockWhole(v) => self.select_block_whole(v),
            SheetSetMsg::SelectBlockCheck(k, v) => self.select_block_check(k, v),
            SheetSetMsg::ToggleDrawing(path) => {
                if !self.sheet_sets.sheet_set.open_drawings.remove(&ss::path_key(&path)) {
                    return self.on_sheet_set(SheetSetMsg::SeeViews(path));
                }
            }
            SheetSetMsg::SeeViews(path) => return self.see_model_views(path),
            SheetSetMsg::PlaceOnSheet(path, view) => return self.start_place_view(path, view),
            SheetSetMsg::ViewReferenceRead(path, view, host, read) => {
                return self.start_place_view_with(path, view, Some((host, read)), read_reference)
            }
            SheetSetMsg::ViewMenu(id, action) => {
                self.sheet_sets.sheet_set.submenu = None;
                return self.view_menu(id, action);
            }
            // Browsers expose no folder picker.
            #[cfg(target_arch = "wasm32")]
            SheetSetMsg::AddLocation | SheetSetMsg::Browse(_) => {}
            #[cfg(not(target_arch = "wasm32"))]
            SheetSetMsg::AddLocation => return pick_folder(SheetSetMsg::LocationPicked),
            SheetSetMsg::LocationPicked(Some(path)) => {
                if let Some(db) = self.sheet_sets.sheet_set.db_mut() {
                    db.add_resource(&path.to_string_lossy());
                }
                self.save_current_sheet_set();
            }
            SheetSetMsg::RemoveLocation(id) => self.remove_component(id),
            SheetSetMsg::OpenDrawing(path) => return self.update(Message::FileOpen(FileOpenMsg::OpenRecent(PathBuf::from(path)))),
            SheetSetMsg::Refresh => self.refresh_current_sheet_set(),
            SheetSetMsg::Menu(id, action) => return self.sheet_set_menu(id, action),
            SheetSetMsg::OpenPicked(Some(path)) => {
                if let Err(e) = self.open_sheet_set(&path, true) {
                    self.command_line.push_error(&format!("{}: {e}", path.display()));
                }
            }
            SheetSetMsg::OpenPicked(None) | SheetSetMsg::ImportPicked(None) | SheetSetMsg::TemplatePicked(None) => {}
            SheetSetMsg::ImportPicked(Some(path)) => return read_imports(vec![path], true),
            SheetSetMsg::FolderPicked(field, Some(path)) => return self.dialog_folder(field, path),
            SheetSetMsg::FolderPicked(_, None) => {}
            SheetSetMsg::TemplatePicked(Some(path)) => return self.properties_template(path),
            // Page setup overrides file: a drawing template, not a folder.
            #[cfg(not(target_arch = "wasm32"))]
            SheetSetMsg::Browse(FieldId::Row(i))
                if matches!(
                    self.sheet_sets.sheet_set.dialog.as_ref(),
                    Some(SsDialog::Properties(p)) if p.rows.get(i).is_some_and(|r| matches!(r.key, RowKey::File(_)))
                ) =>
            {
                return pick_drawing(
                    crate::t!("Select Template"),
                    &[
                        (crate::t!("Drawing Template (*.dwt)"), &["dwt", "DWT"]),
                    ],
                    move |p| SheetSetMsg::FolderPicked(FieldId::Row(i), p),
                )
            }
            #[cfg(not(target_arch = "wasm32"))]
            SheetSetMsg::Browse(field) => {
                return pick_folder(move |p| SheetSetMsg::FolderPicked(field, p))
            }
            SheetSetMsg::BrowseTemplate => return browse_sheet_template(),
            SheetSetMsg::Input(field, v) => self.sheet_sets.sheet_set.dialog_input(field, v),
            SheetSetMsg::Toggle(field, v) => self.toggle_dialog_field(field, v),
            SheetSetMsg::Choose(field, k) => self.sheet_sets.sheet_set.choose(field, k),
            SheetSetMsg::Wizard(w) => self.sheet_sets.sheet_set.on_wizard(w),
            SheetSetMsg::WizardProperties => self.open_wizard_properties(),
            SheetSetMsg::AddCustom => self.start_custom_property(),
            SheetSetMsg::AddCustomCancel => {
                if let Some(SsDialog::Properties(p)) = self.sheet_sets.sheet_set.dialog.as_mut() {
                    p.adding = None;
                }
            }
            SheetSetMsg::AddCustomOk => self.add_custom_property(),
            SheetSetMsg::CustomValue(k, v) => self.set_custom_value(k, v),
            SheetSetMsg::Ok => return self.sheet_set_dialog_ok(),
            SheetSetMsg::Cancel => self.close_sheet_set_dialog(),
            SheetSetMsg::Help => self.command_line.push_info(
                crate::t!("Sheet sets organize layouts from several drawings into one named set of sheets.").as_ref(),
            ),
        }
        Task::none()
    }

    /// Reads the current set again from its file.
    fn refresh_current_sheet_set(&mut self) {
        if let Some(path) = self.sheet_sets.sheet_set.db().and_then(|db| db.path.clone()) {
            match self.read_set_or_ask(&path) {
                Ok(None) => {}
                Ok(Some(db)) => {
                    if let Some(slot) = self.sheet_sets.sheet_set.db_mut() {
                        *slot = db;
                    }
                    self.sheet_sets_changed();
                }
                Err(e) => self.command_line.push_error(&format!("{path}: {e}")),
            }
        }
    }

    fn poll_sheet_set_manager(&mut self) {
        self.poll_sheet_sets();
        // SSMSHEETSTATUS 2: the status is taken again every SSMPOLLTIME seconds.
        let every = iced::time::Duration::from_secs(u64::from(self.sheet_sets.sheet_set.settings.poll_time.max(20)));
        if self.sheet_sets.sheet_set.settings.sheet_status == 2 && self.sheet_sets.sheet_set.status_at.is_none_or(|t| t.elapsed() >= every) {
            self.sheet_sets.sheet_set.refresh_sheet_status();
        }
    }

    /// A double-click: opens a sheet, folds or unfolds anything else.
    fn activate_component(&mut self, id: String) -> Task<Message> {
        self.sheet_sets.sheet_set.selected = Some(id.clone());
        if self.component_kind(&id) == Some(ComponentKind::Sheet) {
            return self.open_sheet(&id);
        }
        if !self.sheet_sets.sheet_set.collapsed.remove(&id) {
            self.sheet_sets.sheet_set.collapsed.insert(id);
        }
        Task::none()
    }

    /// Cancel / × of the sheet set dialogs: the Properties dialog opened from
    /// the wizard goes back to it.
    pub(in crate::app) fn close_sheet_set_dialog(&mut self) {
        match self.sheet_sets.sheet_set.dialog.take() {
            Some(SsDialog::BlockList(b)) => {
                self.sheet_sets.sheet_set.dialog = Some(match b.properties {
                    Some(p) => SsDialog::Properties(*p),
                    None => SsDialog::Category(*b.category),
                })
            }
            Some(SsDialog::SelectBlock(b)) => {
                self.sheet_sets.sheet_set.dialog = Some(match (b.label, b.list.properties) {
                    (true, Some(p)) => SsDialog::Properties(*p),
                    (_, properties) => SsDialog::BlockList(BlockList { properties, ..*b.list }),
                })
            }
            Some(SsDialog::Properties(p)) if p.wizard.is_some() => {
                self.sheet_sets.sheet_set.dialog = p.wizard.map(|w| SsDialog::Wizard(*w));
            }
            _ => self.close_active_modal(),
        }
    }

    fn sheet_set_menu(&mut self, id: String, action: MenuAction) -> Task<Message> {
        let Some(set) = self.sheet_sets.sheet_set.current else {
            return Task::none();
        };
        self.sheet_sets.sheet_set.selected = Some(id.clone());
        let Some(db) = self.sheet_sets.sheet_set.db() else {
            return Task::none();
        };
        // On a sheet, New Sheet and Import work on the subset holding it.
        let id = match action {
            MenuAction::NewSheet | MenuAction::ImportLayout
                if db.find(&id).and_then(ComponentKind::of) == Some(ComponentKind::Sheet) =>
            {
                db.parent_of(&id).map_or(id, |p| p.id().to_string())
            }
            _ => id,
        };
        match action {
            MenuAction::Open => return self.open_sheet(&id),
            MenuAction::NewSheet => {
                let template = template_of(db, &id);
                let form = Form {
                    kind: FormKind::NewSheet,
                    set,
                    component: id.clone(),
                    folder: sheet_folder_of(db, &id),
                    drawing: template
                        .as_ref()
                        .map(|t| format!("{} ({})", t.name, t.file_name))
                        .unwrap_or_else(|| crate::t!("(default new drawing)").into_owned()),
                    ..Form::default()
                };
                // A subset that prompts for its template asks for it first.
                if prompts_for_template(db, &id) {
                    let file = template.map(|t| t.file_name).unwrap_or_default();
                    let layouts = if Path::new(&file).is_file() {
                        match self.drawing_or_read(
                            &file,
                            SheetSetMsg::Menu(id.clone(), MenuAction::NewSheet),
                        ) {
                            Ok(doc) => paper_layouts(&doc).into_iter().map(|(n, _)| n).collect(),
                            Err(task) => return task,
                        }
                    } else {
                        Vec::new()
                    };
                    self.sheet_sets.sheet_set.dialog = Some(SsDialog::Template(TemplatePick {
                        form,
                        file,
                        layouts,
                        layout: 0,
                    }));
                } else {
                    self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(form));
                }
                self.active_modal = Some(crate::app::ModalKind::SheetSet);
            }
            MenuAction::NewSubset => {
                let mut n = 1;
                let parent = db.find(&id);
                while parent.is_some_and(|p| {
                    p.children
                        .iter()
                        .any(|c| c.prop("Name") == Some(format!("New Subset ({n})").as_str()))
                }) {
                    n += 1;
                }
                self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(Form {
                    kind: FormKind::NewSubset,
                    set,
                    component: id.clone(),
                    title: format!("New Subset ({n})"),
                    folder: sheet_folder_of(db, &id),
                    publish: true,
                    ..Form::default()
                }));
                self.active_modal = Some(crate::app::ModalKind::SheetSet);
            }
            MenuAction::ImportLayout => {
                self.sheet_sets.sheet_set_import_parent = Some(id);
                return Task::perform(
                    async {
                        crate::sys::file_dialog()
                            .set_title(crate::t!("Select Drawing").as_ref())
                            .add_filter(crate::t!("Drawing (*.dwg)").as_ref(), &["dwg", "DWG"])
                            .pick_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h))
                    },
                    |p| Message::SheetSet(SheetSetMsg::ImportPicked(p)),
                );
            }
            MenuAction::Rename => {
                self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(rename_form(db, set, &id)));
                self.active_modal = Some(crate::app::ModalKind::SheetSet);
            }
            MenuAction::Remove => {
                // A sheet asks first; a subset can only be removed while empty.
                if db.find(&id).and_then(ComponentKind::of) == Some(ComponentKind::Sheet) {
                    let sheet = db.find(&id).map(ss::number_and_title).unwrap_or_default();
                    let question = crate::tf!(
                        "Are you sure that you want to remove {} Sheet from {} Sheet Set?",
                        sheet,
                        db.name()
                    )
                    .into_owned();
                    self.sheet_sets.sheet_set.dialog = Some(SsDialog::Confirm(set, id.clone(), question));
                    self.active_modal = Some(crate::app::ModalKind::SheetSet);
                } else if db
                    .find(&id)
                    .is_some_and(|el| el.children.iter().all(|c| ComponentKind::of(c).is_none()))
                {
                    if let Some(db) = self.sheet_sets.sheet_set.db_mut() {
                        db.remove(&id);
                    }
                    self.sheet_sets.sheet_set.selected = None;
                    self.save_current_sheet_set();
                }
            }
            MenuAction::Properties => {
                let p = build_properties(db, &id, Some(set));
                self.sheet_sets.sheet_set.dialog = Some(SsDialog::Properties(p));
                self.active_modal = Some(crate::app::ModalKind::SheetSet);
            }
            MenuAction::Close => {
                self.sheet_sets.sheet_set.sets.remove(set);
                self.sheet_sets.sheet_set.current = (!self.sheet_sets.sheet_set.sets.is_empty()).then_some(0);
                self.sheet_sets.sheet_set.selected = None;
                self.sheet_sets_changed();
            }
        }
        Task::none()
    }

    /// Open a sheet's drawing (or switch to it) at the sheet's layout.
    fn open_sheet(&mut self, id: &str) -> Task<Message> {
        let Some(reference) = self
            .sheet_sets.sheet_set
            .db()
            .and_then(|db| db.layout_reference(id, "Layout"))
        else {
            return Task::none();
        };
        let path = PathBuf::from(&reference.file_name);
        if let Some(k) = self.tab_showing(&path) {
            self.refresh_open_sheet_fields(k);
            return Task::batch([
                self.update(Message::Tab(TabMsg::Switch(k))),
                Task::done(Message::Layout(LayoutMsg::Switch(reference.name))),
            ]);
        }
        if !path.exists() {
            self.command_line
                .push_error(crate::tf!("Sheet drawing not found: {}", path.display()).as_ref());
            return Task::none();
        }
        self.sheet_sets.sheet_set_pending_layout = Some((ss::path_key(&reference.file_name), reference.name));
        self.update(Message::FileOpen(FileOpenMsg::OpenRecent(path)))
    }

    /// A sheet's fields show the open sets' current values: every way a
    /// drawing is opened or brought forward runs this (#5026).
    pub(in crate::app) fn refresh_open_sheet_fields(&mut self, i: usize) {
        if !self.sheet_sets.sheet_set.sets.is_empty() && refresh_sheet_fields(&mut self.tabs[i].scene) {
            self.tabs[i].dirty = true;
        }
    }

    /// After a drawing opened: switch to the sheet layout that was asked for,
    /// and locate the sheet set the drawing names (SSLOCATE / SSMAUTOOPEN).
    pub(in crate::app) fn sheet_set_after_open(&mut self, i: usize) -> Task<Message> {
        let mut task = Task::none();
        self.refresh_open_sheet_fields(i);
        let path = self.tabs[i]
            .current_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string());
        if let (Some(path), Some((want, layout))) =
            (path.as_ref(), self.sheet_sets.sheet_set_pending_layout.as_ref())
        {
            if ss::path_key(path) == *want {
                task = Task::done(Message::Layout(LayoutMsg::Switch(layout.clone())));
                self.sheet_sets.sheet_set_pending_layout = None;
                if let Some(view) = self.sheet_sets.sheet_set.pending_view.take() {
                    task = task.chain(Task::done(Message::Command(format!("VIEW RESTORE {view}"))));
                }
            }
        }
        self.locate_sheet_set(i);
        task
    }

    /// Opens the sheet set that the drawing names (SSLOCATE / SSMAUTOOPEN). It
    /// waits while the set or its files are on a server that is not allowed.
    pub(in crate::app) fn locate_sheet_set(&mut self, i: usize) {
        if self.sheet_sets.sheet_set.settings.locate != 1
            || self.tabs[i]
                .scene
                .session
                .document
                .sheet_set_data()
                .is_none()
        {
            return;
        }
        let found = self.named_sheet_set(i);
        self.sheet_sets.sheet_set.found = found
            .as_ref()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        if !self.sheet_set_servers(i).is_empty() {
            return;
        }
        if let Some(found) = found {
            let show = self.sheet_sets.sheet_set.settings.auto_open == 1;
            if let Err(e) = self.open_sheet_set(&found, show) {
                self.command_line
                    .push_error(&format!("{}: {e}", found.display()));
            }
        }
    }

    /// The sheet set file that the drawing names. A moved set is looked for
    /// next to the drawing.
    fn named_sheet_set(&self, i: usize) -> Option<PathBuf> {
        let data = self.tabs[i].scene.session.document.sheet_set_data()?;
        let named = PathBuf::from(&data.sheet_set_file_name);
        if crate::servers::allowed(&data.sheet_set_file_name) && named.exists() {
            return Some(named);
        }
        let beside = self.tabs[i]
            .current_path
            .as_deref()?
            .parent()?
            .join(named.file_name()?);
        beside.exists().then_some(beside)
    }

    /// The servers that opening the drawing's sheet set needs and that are not
    /// allowed: that of the set, and those of its sheets and folders.
    pub(in crate::app) fn sheet_set_servers(&self, i: usize) -> Vec<String> {
        if self.sheet_sets.sheet_set.settings.locate != 1 {
            return Vec::new();
        }
        let mut found = Vec::new();
        if let Some(data) = self.tabs[i].scene.session.document.sheet_set_data() {
            if !crate::servers::allowed(&data.sheet_set_file_name) {
                found.extend(crate::servers::server_of(&data.sheet_set_file_name));
            }
        }
        let set = self
            .named_sheet_set(i)
            .and_then(|path| read_set(&path.to_string_lossy()).ok());
        if let Some(set) = set {
            found.extend(servers_of_set(&set));
        }
        found.sort();
        found.dedup();
        found
    }

    /// Before a native save: a drawing that is a sheet of an open set records
    /// its link (`AcSheetSetData`), as the reference does when it saves a
    /// sheet while its set is open.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn stamp_sheet_set_data(&mut self, i: usize) {
        let Some(path) = self.tabs[i]
            .current_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
        else {
            return;
        };
        let layout = self.tabs[i].scene.session.current_layout.clone();
        let layouts = paper_layouts(&self.tabs[i].scene.session.document);
        for db in &self.sheet_sets.sheet_set.sets {
            let wanted = (!layout.eq_ignore_ascii_case("Model")).then_some(layout.as_str());
            let Some(sheet) = db.sheet_for(&path, wanted) else {
                continue;
            };
            let Some(reference) = db.layout_reference(sheet.id(), "Layout") else {
                continue;
            };
            let handle = layouts
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(&reference.name))
                .map(|(_, h)| h.to_lowercase())
                .unwrap_or_else(|| reference.handle.to_lowercase());
            let doc = &mut self.tabs[i].scene.session.document;
            let previous = doc.sheet_set_data().unwrap_or_default();
            doc.set_sheet_set_data(&SheetSetData {
                layout_handle: handle,
                layout_name: reference.name,
                sheet_dwg_name: ss::native_path(&path),
                sheet_set_file_name: ss::native_path(db.path.as_deref().unwrap_or_default()),
                sheet_set_version: db.file_revision(),
                update_count: previous.update_count + 1,
                update_time: utc_stamp(),
            });
            return;
        }
    }

    fn dialog_folder(&mut self, field: FieldId, path: PathBuf) -> Task<Message> {
        if field == FieldId::AddFolder {
            return self.wizard_add_folder(path);
        }
        self.sheet_sets.sheet_set.dialog_input(field, path.to_string_lossy().to_string());
        Task::none()
    }

    /// The wizard's Browse for existing drawings: the folder's drawings are
    /// read off the UI thread.
    fn wizard_add_folder(&mut self, path: PathBuf) -> Task<Message> {
        let Some(SsDialog::Wizard(w)) = self.sheet_sets.sheet_set.dialog.as_ref() else {
            return Task::none();
        };
        if w.folders.contains(&path.to_string_lossy().to_string()) {
            return Task::none();
        }
        crate::app::update::background_task(
            crate::t!("Sheet Set Manager"),
            move || {
                let found = scan_folder(&path);
                (path, found)
            },
            |(path, found)| Message::SheetSet(SheetSetMsg::FolderScanned(path, found)),
        )
    }

    fn folder_scanned(&mut self, path: PathBuf, found: Vec<FoundLayout>) {
        let Some(SsDialog::Wizard(w)) = self.sheet_sets.sheet_set.dialog.as_mut() else {
            return;
        };
        let folder = path.to_string_lossy().to_string();
        if !w.folders.contains(&folder) {
            w.layouts.extend(found);
            w.folders.push(folder);
        }
    }

    /// The drawings picked for Import, read: a new Import dialog for the
    /// subset whose menu asked, or the open dialog's rows replaced.
    fn import_read(&mut self, new_form: bool, read: Vec<(PathBuf, ImportRead)>) {
        let set = match self.sheet_sets.sheet_set.dialog.as_ref() {
            _ if new_form => self.sheet_sets.sheet_set.current,
            Some(SsDialog::Form(f)) => Some(f.set),
            _ => None,
        };
        let Some(db) = set.and_then(|k| self.sheet_sets.sheet_set.sets.get(k)) else {
            return;
        };
        let mut rows = Vec::new();
        let mut errors = Vec::new();
        for (path, r) in read {
            match r {
                Ok((layouts, link)) => rows.extend(import_rows(&path, layouts, link.as_ref(), db)),
                Err(e) => errors.push(format!("{}: {e}", path.display())),
            }
        }
        let failed = !errors.is_empty();
        for e in errors {
            self.command_line.push_error(&e);
        }
        if !new_form {
            // The drawings picked replace the list.
            if let Some(SsDialog::Form(f)) = self.sheet_sets.sheet_set.dialog.as_mut() {
                if !rows.is_empty() {
                    f.rows = rows;
                }
            }
            return;
        }
        let (Some(set), Some(parent)) = (set, self.sheet_sets.sheet_set_import_parent.take()) else {
            return;
        };
        if failed {
            return;
        }
        self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(Form {
            kind: FormKind::ImportLayout,
            set,
            component: parent,
            rows,
            prefix: true,
            ..Form::default()
        }));
        self.active_modal = Some(crate::app::ModalKind::SheetSet);
    }

    /// A form back in its dialog with error `e`; on the command line when
    /// another dialog opened while a worker wrote its drawing.
    fn form_error(&mut self, f: Form, e: String) -> Task<Message> {
        if self.sheet_sets.sheet_set.dialog.is_none() {
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(Form {
                error: Some(e),
                ..f
            }));
        } else {
            self.command_line.push_error(&e);
        }
        Task::none()
    }

    /// Rename & Renumber: number and title into the set, and the layout and
    /// drawing file renamed when they changed; then `step`: OK (`None`)
    /// closes the dialog, Previous / Next (`Some(forward)`) go to that
    /// sheet. A closed drawing's layout is renamed in its file on a worker
    /// first (`writer`; `written` once it is).
    fn apply_rename(
        &mut self,
        f: Form,
        step: Option<bool>,
        written: bool,
        writer: RenameWriter,
    ) -> Task<Message> {
        let Some(db) = self.sheet_sets.sheet_set.sets.get(f.set) else {
            return self.rename_done(f, step);
        };
        let old = db
            .layout_reference(&f.component, "Layout")
            .unwrap_or_default();
        let new_layout = f.layout_name.trim().to_string();
        let new_file = if old.file_name.is_empty() || f.file_name.trim().is_empty() {
            old.file_name.clone()
        } else {
            Path::new(&f.folder)
                .join(f.file_name.trim())
                .to_string_lossy()
                .to_string()
        };
        let file_changed =
            !old.file_name.is_empty() && ss::path_key(&new_file) != ss::path_key(&old.file_name);
        let layout_changed =
            !old.name.is_empty() && !new_layout.is_empty() && new_layout != old.name;
        let open_tab = self.tab_showing(Path::new(&old.file_name));
        if file_changed {
            if open_tab.is_some() {
                return self.form_error(
                    f,
                    crate::t!("The drawing is open; close it to rename its file.").into_owned(),
                );
            }
            if Path::new(&new_file).exists() {
                let e = crate::tf!("{} already exists.", new_file).into_owned();
                return self.form_error(f, e);
            }
        }
        if layout_changed {
            match open_tab {
                Some(k) => {
                    self.push_undo_snapshot(k, "LAYOUT RENAME");
                    let scene = &mut self.tabs[k].scene;
                    scene.rename_layout(&old.name, &new_layout);
                    if scene.session.current_layout == old.name {
                        scene.set_current_layout(new_layout.clone());
                    }
                    if let Some(mut link) = scene.session.document.sheet_set_data() {
                        link.layout_name = new_layout.clone();
                        scene.session.document.set_sheet_set_data(&link);
                    }
                    self.tabs[k].dirty = true;
                }
                // The closed drawing is read and written back on a worker;
                // this runs again when it is written.
                None if !written => {
                    let path = PathBuf::from(&old.file_name);
                    let (from, to, backup) = (old.name.clone(), new_layout, self.prefs.backup_on_save);
                    let context = crate::t!("Rename & Renumber Sheet").into_owned();
                    return crate::app::update::background_task(
                        context.clone(),
                        move || caught(&context, || writer(&path, &from, &to, backup)),
                        move |written| {
                            Message::SheetSet(SheetSetMsg::RenameWritten(
                                Box::new(f),
                                step,
                                written,
                            ))
                        },
                    );
                }
                None => {}
            }
        }
        if file_changed {
            if let Err(e) = std::fs::rename(&old.file_name, &new_file) {
                return self.form_error(f, e.to_string());
            }
        }
        let Some(db) = self.sheet_sets.sheet_set.sets.get_mut(f.set) else {
            return self.rename_done(f, step);
        };
        if let Some(el) = db.find_mut(&f.component) {
            el.set_prop("Number", f.number.trim());
            el.set_prop("Title", f.title.trim());
        }
        if layout_changed || file_changed {
            db.set_layout_reference(
                &f.component,
                "Layout",
                &LayoutReference {
                    file_name: ss::native_path(&new_file),
                    name: if layout_changed { new_layout } else { old.name },
                    handle: old.handle,
                },
            );
        }
        self.rename_done(f, step)
    }

    /// Rename & Renumber < Previous / Next >: apply, then the neighbouring sheet.
    fn rename_step(&mut self, forward: bool) -> Task<Message> {
        let Some(SsDialog::Form(f)) = self.sheet_sets.sheet_set.dialog.take() else {
            return Task::none();
        };
        if f.kind == FormKind::RenameView {
            let Some(db) = self.sheet_sets.sheet_set.sets.get_mut(f.set) else {
                return Task::none();
            };
            if let Some(el) = db.find_mut(&f.component) {
                if f.number.trim().is_empty() {
                    el.remove_named("Number");
                } else {
                    el.set_prop("Number", f.number.trim());
                }
                el.set_prop("Title", f.title.trim());
            }
            let ids: Vec<String> = db
                .sheets()
                .into_iter()
                .flat_map(|s| db.sheet_views(s))
                .map(|v| v.id().to_string())
                .collect();
            let k = ids.iter().position(|i| *i == f.component).unwrap_or(0);
            let next = if forward {
                (k + 1).min(ids.len().saturating_sub(1))
            } else {
                k.saturating_sub(1)
            };
            let form = ids.get(next).map(|id| view_form(db, f.set, id));
            self.sheet_sets.sheet_set.current = Some(f.set);
            self.save_current_sheet_set();
            match form {
                Some(form) => self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(form)),
                None => self.close_active_modal(),
            }
            return Task::none();
        }
        self.apply_rename(f, Some(forward), false, write_renamed_layout)
    }

    /// Rename & Renumber applied: OK (`step` `None`) closes the dialog;
    /// Previous / Next go to that sheet.
    fn rename_done(&mut self, f: Form, step: Option<bool>) -> Task<Message> {
        self.sheet_sets.sheet_set.current = Some(f.set);
        self.save_current_sheet_set();
        let Some(forward) = step else {
            self.close_active_modal();
            return Task::none();
        };
        let Some(db) = self.sheet_sets.sheet_set.sets.get(f.set) else {
            return Task::none();
        };
        let ids: Vec<String> = db.sheets().iter().map(|s| s.id().to_string()).collect();
        let k = ids.iter().position(|i| *i == f.component).unwrap_or(0);
        let next = if forward {
            (k + 1).min(ids.len().saturating_sub(1))
        } else {
            k.saturating_sub(1)
        };
        let Some(id) = ids.get(next) else {
            self.close_active_modal();
            return Task::none();
        };
        let mut form = rename_form(db, f.set, id);
        form.rename = f.rename;
        crate::ui::window::sheet_set::follow_rename(&mut form);
        self.sheet_sets.sheet_set.selected = Some(id.clone());
        self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(form));
        Task::none()
    }

    /// The View Category dialog for a new (`None`) or existing category.
    fn open_category(&mut self, id: Option<String>) {
        let Some(c) = self.sheet_sets.sheet_set.current.and_then(|set| self.category_for(set, id)) else {
            return;
        };
        self.sheet_sets.sheet_set.dialog = Some(SsDialog::Category(c));
        self.active_modal = Some(crate::app::ModalKind::SheetSet);
    }

    /// Sheet Set Properties' Callout blocks (List of Blocks) or Label block
    /// for views (Select Block); both go back to the Properties dialog.
    fn edit_set_blocks(&mut self, label: bool) {
        let Some(SsDialog::Properties(p)) = self.sheet_sets.sheet_set.dialog.take() else {
            return;
        };
        // The wizard's draft set has no index to read blocks through.
        let c = p.set.and_then(|set| {
            p.callouts
                .as_deref()
                .cloned()
                .or_else(|| self.category_for(set, None))
        });
        let Some(c) = c else {
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::Properties(p));
            return;
        };
        let blocks = if label {
            Vec::new()
        } else {
            c.blocks.iter().map(|(id, l, _)| (id.clone(), l.clone())).collect()
        };
        let list = BlockList {
            category: Box::new(c),
            blocks,
            selected: None,
            preview: None,
            properties: Some(Box::new(p)),
        };
        self.sheet_sets.sheet_set.dialog = Some(if label {
            SsDialog::SelectBlock(SelectBlock {
                list: Box::new(list),
                file: String::new(),
                whole: true,
                names: Vec::new(),
                preview: None,
                error: None,
                label: true,
            })
        } else {
            SsDialog::BlockList(list)
        });
    }

    /// A View Category dialog's content for category `id` of set `set`
    /// (`None`: a new one, every callout block checked).
    fn category_for(&self, set: usize, id: Option<String>) -> Option<Category> {
        let db = self.sheet_sets.sheet_set.sets.get(set)?;
        let used = id.as_deref().map(|i| db.category_blocks(i));
        let blocks = db
            .callout_blocks()
            .iter()
            .map(|b| {
                let label = format!("{} ({})", b.prop("Name").unwrap_or(""), db.resolve_file(b));
                let on = used.as_ref().is_none_or(|u| u.iter().any(|x| x == b.id()));
                (b.id().to_string(), label, on)
            })
            .collect();
        let name = id
            .as_deref()
            .and_then(|i| db.find(i))
            .and_then(|c| c.prop("Name"))
            .unwrap_or("")
            .to_string();
        Some(Category {
            set,
            id,
            name,
            blocks,
            removed: Vec::new(),
            error: None,
        })
    }

    fn category_ok(&mut self, mut c: Category) {
        let name = c.name.trim().to_string();
        if name.is_empty() {
            c.error = Some(crate::t!("The category name cannot be empty.").into_owned());
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::Category(c));
            return;
        }
        self.close_active_modal();
        let Some(db) = self.sheet_sets.sheet_set.sets.get_mut(c.set) else {
            return;
        };
        let used = apply_block_list(db, &c);
        db.set_view_category(c.id.as_deref(), &name, &used);
        self.sheet_sets.sheet_set.current = Some(c.set);
        self.save_current_sheet_set();
    }

    /// Select Block: read a drawing's named blocks.
    fn select_block_file(&mut self, path: PathBuf) -> Task<Message> {
        let file = path.to_string_lossy().to_string();
        let doc = match self.drawing_or_read(&file, SheetSetMsg::SelectBlockPicked(Some(path))) {
            Ok(doc) => doc,
            Err(task) => return task,
        };
        let mut names: Vec<(String, String, bool)> = doc
            .block_records
            .iter()
            .filter(|b| !b.name.starts_with('*') && !b.is_layout())
            .map(|b| (b.name.clone(), format!("{:X}", b.handle.value()), false))
            .collect();
        names.sort();
        drop(doc);
        // The whole drawing is the first preview.
        let preview = self.block_preview(&file, "");
        if let Some(SsDialog::SelectBlock(b)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            b.file = file;
            b.names = names;
            b.preview = preview;
            b.error = None;
        }
        Task::none()
    }



    fn properties_template(&mut self, path: PathBuf) -> Task<Message> {
        let file = path.to_string_lossy().to_string();
        let layouts = match self.drawing_or_read(&file, SheetSetMsg::TemplatePicked(Some(path))) {
            Ok(doc) => paper_layouts(&doc),
            Err(task) => return task,
        };
        if let Some(SsDialog::Template(t)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            t.file = file;
            t.layouts = layouts.into_iter().map(|(n, _)| n).collect();
            t.layout = 0;
            return Task::none();
        }
        let Some(SsDialog::Properties(p)) = self.sheet_sets.sheet_set.dialog.as_mut() else {
            return Task::none();
        };
        match layouts.first() {
            Some((name, _)) => {
                if let Some(row) = p.rows.iter_mut().find(|r| r.key == RowKey::Template) {
                    row.value = format!("{name} ({file})");
                }
                p.template = Some((file, name.clone()));
                p.error = None;
            }
            None => {
                p.error = Some(
                    crate::t!("The drawing has no layout to use as a sheet template.").into_owned(),
                )
            }
        }
        Task::none()
    }

    fn sheet_set_dialog_ok(&mut self) -> Task<Message> {
        match self.sheet_sets.sheet_set.dialog.take() {
            Some(SsDialog::Wizard(w)) => self.finish_wizard(w),
            Some(SsDialog::Properties(p)) => {
                self.apply_properties(p);
                Task::none()
            }
            Some(SsDialog::Form(f)) => self.form_ok(f),
            Some(SsDialog::Confirm(set, id, _)) => {
                self.close_active_modal();
                if let Some(db) = self.sheet_sets.sheet_set.sets.get_mut(set) {
                    db.remove(&id);
                }
                self.sheet_sets.sheet_set.current = Some(set);
                self.sheet_sets.sheet_set.selected = None;
                self.save_current_sheet_set();
                Task::none()
            }
            Some(SsDialog::Template(t)) => {
                let mut form = t.form;
                if let Some(layout) = t.layouts.get(t.layout) {
                    form.drawing = format!("{layout} ({})", t.file);
                    form.template = Some((t.file, layout.clone()));
                }
                self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(form));
                Task::none()
            }
            Some(SsDialog::Category(c)) => {
                self.category_ok(c);
                Task::none()
            }
            // List of Blocks: the list goes back to the View Category or
            // Sheet Set Properties dialog.
            Some(SsDialog::BlockList(b)) => {
                let properties = b.properties;
                let mut c = *b.category;
                for (id, _, _) in &c.blocks {
                    if !id.starts_with("new:") && !b.blocks.iter().any(|(k, _)| k == id) {
                        c.removed.push(id.clone());
                    }
                }
                c.blocks = b
                    .blocks
                    .into_iter()
                    .map(|(id, label)| {
                        let on = c
                            .blocks
                            .iter()
                            .find(|(k, _, _)| *k == id)
                            .is_none_or(|(_, _, on)| *on);
                        (id, label, on)
                    })
                    .collect();
                self.sheet_sets.sheet_set.dialog = Some(match properties {
                    Some(mut p) => {
                        let names = c.blocks.iter().map(|(_, label, _)| label.as_str());
                        let value = names.collect::<Vec<_>>().join("; ");
                        if let Some(r) = p.rows.iter_mut().find(|r| r.key == RowKey::Callouts) {
                            r.value = value;
                        }
                        p.callouts = Some(Box::new(c));
                        SsDialog::Properties(*p)
                    }
                    None => SsDialog::Category(c),
                });
                Task::none()
            }
            // Select Block: the whole drawing or its checked blocks join the list.
            Some(SsDialog::SelectBlock(mut b)) => {
                if b.file.is_empty() {
                    b.error = Some(crate::t!("Enter the drawing file name.").into_owned());
                    self.sheet_sets.sheet_set.dialog = Some(SsDialog::SelectBlock(b));
                    return Task::none();
                }
                let file = ss::native_path(&b.file);
                if b.label {
                    let picked = if b.whole {
                        let stem = Path::new(&file)
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_default();
                        Some((stem, String::new()))
                    } else {
                        b.names.iter().find(|n| n.2).map(|n| (n.0.clone(), n.1.clone()))
                    };
                    let (Some((name, handle)), Some(mut p)) = (picked, b.list.properties.clone()) else {
                        b.error = Some(crate::t!("Select block").into_owned());
                        self.sheet_sets.sheet_set.dialog = Some(SsDialog::SelectBlock(b));
                        return Task::none();
                    };
                    if let Some(r) = p.rows.iter_mut().find(|r| r.key == RowKey::LabelBlock) {
                        r.value = format!("{name} ({file})");
                    }
                    p.label_block = Some((file, name, handle));
                    self.sheet_sets.sheet_set.dialog = Some(SsDialog::Properties(*p));
                    return Task::none();
                }
                let mut list = *b.list;
                if b.whole {
                    let stem = Path::new(&file)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    list.blocks
                        .push((format!("new:{file}|{stem}|"), format!("{stem} ({file})")));
                } else {
                    for (name, handle, _) in b.names.into_iter().filter(|n| n.2) {
                        list.blocks.push((
                            format!("new:{file}|{name}|{handle}"),
                            format!("{name} ({file})"),
                        ));
                    }
                }
                self.sheet_sets.sheet_set.dialog = Some(SsDialog::BlockList(list));
                Task::none()
            }
            None => Task::none(),
        }
    }

    fn finish_wizard(&mut self, mut w: Wizard) -> Task<Message> {
        crate::ui::window::sheet_set::sync_wizard_draft(&mut w);
        let path = crate::ui::window::sheet_set::wizard_dst_path(&w);
        crate::servers::allow_chosen(Path::new(&w.folder));
        if w.name.trim().is_empty() || !Path::new(&w.folder).is_dir() {
            w.error = Some(
                crate::t!("The folder for the sheet set data file does not exist.").into_owned(),
            );
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::Wizard(w));
            return Task::none();
        }
        if Path::new(&path).exists() {
            w.error = Some(crate::tf!("{} already exists.", path).into_owned());
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::Wizard(w));
            return Task::none();
        }
        let mut db = w.draft.clone();
        db.path = Some(path.clone());
        let set = db.sheet_set().id().to_string();
        // Written again now the `.dst` has a place, so it carries its relative path.
        let location = db
            .file_reference(&set, "NewSheetLocation")
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| w.folder.clone());
        db.set_file_reference(&set, "NewSheetLocation", &location);
        // Existing drawings: a subset per folder, a sheet per chosen layout.
        if w.existing {
            for folder in &w.folders {
                let chosen: Vec<&FoundLayout> = w
                    .layouts
                    .iter()
                    .filter(|l| l.on && &l.folder == folder)
                    .collect();
                if chosen.is_empty() {
                    continue;
                }
                let name = Path::new(folder)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let Some(sub) = db.add_subset(&set, &name, "") else {
                    continue;
                };
                if w.hierarchy {
                    db.set_file_reference(&sub, "NewSheetLocation", folder);
                }
                for l in chosen {
                    let stem = Path::new(&l.file)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if let Some(sheet) =
                        db.add_sheet(&sub, "", &format!("{stem} - {}", l.layout), "")
                    {
                        db.set_layout_reference(
                            &sheet,
                            "Layout",
                            &LayoutReference {
                                file_name: l.file.clone(),
                                name: l.layout.clone(),
                                handle: l.handle.clone(),
                            },
                        );
                    }
                }
            }
        }
        if let Err(e) = write_set(&mut db, &path) {
            w.error = Some(e);
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::Wizard(w));
            return Task::none();
        }
        self.close_active_modal();
        if let Err(e) = self.open_sheet_set(Path::new(&path), true) {
            self.command_line.push_error(&e);
        }
        Task::none()
    }

    fn apply_properties(&mut self, mut p: Properties) {
        // Back to the wizard: the draft takes the edits.
        if let Some(mut w) = p.wizard.take() {
            write_properties(&mut w.draft, &p);
            let set = w.draft.sheet_set();
            w.name = set.prop("Name").unwrap_or("").to_string();
            w.description = set.prop("Desc").unwrap_or("").to_string();
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::Wizard(*w));
            return;
        }
        self.close_active_modal();
        let Some(db) = p.set.and_then(|k| self.sheet_sets.sheet_set.sets.get_mut(k)) else {
            return;
        };
        write_properties(db, &p);
        self.sheet_sets.sheet_set.current = p.set;
        self.save_current_sheet_set();
    }

    fn form_ok(&mut self, mut f: Form) -> Task<Message> {
        let Some(db) = self.sheet_sets.sheet_set.sets.get_mut(f.set) else {
            self.close_active_modal();
            return Task::none();
        };
        match f.kind {
            FormKind::Rename => return self.apply_rename(f, None, false, write_renamed_layout),
            FormKind::NewSubset => {
                let name = f.title.trim().to_string();
                if name.is_empty() {
                    f.error = Some(crate::t!("The subset name cannot be empty.").into_owned());
                    self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(f));
                    return Task::none();
                }
                let parent_folder = sheet_folder_of(db, &f.component);
                if let Some(sub) = db.add_subset(&f.component, &name, "New subset added") {
                    // Folder hierarchy: the parent's location + the subset name, created now.
                    let folder = if f.hierarchy {
                        let folder = Path::new(&parent_folder).join(&name);
                        let _ = std::fs::create_dir_all(&folder);
                        folder.to_string_lossy().to_string()
                    } else {
                        let typed = f.folder.trim();
                        if typed != parent_folder {
                            crate::servers::allow_chosen(Path::new(typed));
                        }
                        typed.to_string()
                    };
                    if !folder.is_empty() {
                        db.set_file_reference(&sub, "NewSheetLocation", &folder);
                    }
                    if !f.publish {
                        if let Some(el) = db.find_mut(&sub) {
                            el.set_prop_vt("OverrideSheetPublish", 2, "-1");
                        }
                    }
                }
            }
            FormKind::ImportLayout => {
                let chosen: Vec<&ImportRow> = f.rows.iter().filter(|r| r.on && !r.taken).collect();
                if chosen.is_empty() {
                    f.error = Some(crate::t!("The drawing has no layout to import.").into_owned());
                    self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(f));
                    return Task::none();
                }
                for r in chosen {
                    let stem = Path::new(&r.drawing)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let title = if f.prefix {
                        format!("{stem} - {}", r.layout)
                    } else {
                        r.layout.clone()
                    };
                    if let Some(sheet) = db.add_sheet(&f.component, "", &title, "") {
                        db.set_layout_reference(
                            &sheet,
                            "Layout",
                            &LayoutReference {
                                file_name: r.drawing.clone(),
                                name: r.layout.clone(),
                                handle: r.handle.clone(),
                            },
                        );
                    }
                }
            }
            FormKind::NewSheet => return self.create_sheet(f),
            FormKind::RenameView => {
                if let Some(el) = db.find_mut(&f.component) {
                    if f.number.trim().is_empty() {
                        el.remove_named("Number");
                    } else {
                        el.set_prop("Number", f.number.trim());
                    }
                    el.set_prop("Title", f.title.trim());
                }
            }
        }
        self.close_active_modal();
        self.sheet_sets.sheet_set.current = Some(f.set);
        self.save_current_sheet_set();
        Task::none()
    }

    /// New Sheet: a drawing in the sheet folder holding one layout, named
    /// "Number Title", from the sheet creation template (a new drawing's
    /// Layout1 when the set names none); then the sheet and its layout
    /// reference, and the drawing opens at it.
    fn create_sheet(&mut self, f: Form) -> Task<Message> {
        self.create_sheet_with(f, write_new_sheet)
    }

    /// [`Self::create_sheet`] with the writer of the sheet drawing.
    fn create_sheet_with(&mut self, mut f: Form, writer: SheetWriter) -> Task<Message> {
        let fail = |app: &mut Self, f: Form, e: String| app.form_error(f, e);
        let title = f.title.trim().to_string();
        if title.is_empty() {
            return fail(
                self,
                f,
                crate::t!("The sheet title cannot be empty.").into_owned(),
            );
        }
        let stem = if f.file_name.trim().is_empty() {
            format!("{} {}", f.number.trim(), title).trim().to_string()
        } else {
            f.file_name.trim().trim_end_matches(".dwg").to_string()
        };
        let folder = PathBuf::from(f.folder.trim());
        if std::fs::create_dir_all(&folder).is_err() {
            return fail(
                self,
                f,
                crate::t!("The sheet folder cannot be created.").into_owned(),
            );
        }
        let path = folder.join(format!("{stem}.dwg"));
        if path.exists() {
            return fail(
                self,
                f,
                crate::tf!("{} already exists.", path.display()).into_owned(),
            );
        }
        let layout_name = format!("{} {}", f.number.trim(), title).trim().to_string();
        let template = match f.template.clone() {
            Some((file_name, name)) => Some(LayoutReference {
                file_name,
                name,
                handle: String::new(),
            }),
            None => self
                .sheet_sets.sheet_set
                .sets
                .get(f.set)
                .and_then(|db| template_of(db, &f.component)),
        };
        f.number = f.number.trim().to_string();
        let Some(db) = self.sheet_sets.sheet_set.sets.get(f.set) else {
            return Task::none();
        };
        // The drawing is written first, on a worker: a failed save leaves no
        // sheet in the set. It records the revision the set's next write
        // counts up to.
        let write = NewSheetWrite {
            file: ss::native_path(&path.to_string_lossy()),
            path,
            template: template.map(|t| (t.file_name, t.name)),
            layout_name,
            dst: db.path.clone().unwrap_or_default(),
            version: db.file_revision() + 1,
        };
        let context = crate::t!("New Sheet").into_owned();
        crate::app::update::background_task(
            context.clone(),
            {
                let write = write.clone();
                move || caught(&context, || writer(&write))
            },
            move |written| {
                Message::SheetSet(SheetSetMsg::SheetWritten(
                    Box::new(f),
                    Box::new(write),
                    written,
                ))
            },
        )
    }

    /// New Sheet: the drawing is written (its layout handle, or why not);
    /// the sheet and its layout reference join the set, and the drawing
    /// opens at it.
    fn finish_new_sheet(
        &mut self,
        f: Form,
        write: NewSheetWrite,
        written: Result<String, String>,
    ) -> Task<Message> {
        let handle = match written {
            Ok(handle) => handle,
            Err(e) => return self.form_error(f, e),
        };
        let title = f.title.trim().to_string();
        let Some(db) = self.sheet_sets.sheet_set.sets.get_mut(f.set) else {
            return Task::none();
        };
        let Some(sheet) = db.add_sheet(&f.component, &f.number, &title, "") else {
            return Task::none();
        };
        db.set_layout_reference(
            &sheet,
            "Layout",
            &LayoutReference {
                file_name: write.file,
                name: write.layout_name,
                handle,
            },
        );
        if let Err(e) = write_set(db, &write.dst) {
            self.command_line.push_error(&format!("{}: {e}", write.dst));
            if let Ok(Some(fresh)) = self.read_set_or_ask(&write.dst) {
                if let Some(db) = self.sheet_sets.sheet_set.sets.get_mut(f.set) {
                    *db = fresh;
                }
            }
        }
        // "Open in drawing editor" (off by default) opens the new sheet.
        self.close_active_modal();
        self.sheet_sets.sheet_set.current = Some(f.set);
        self.sheet_sets.sheet_set.selected = Some(sheet.clone());
        self.sheet_sets_changed();
        if f.open_after {
            return self.open_sheet(&sheet);
        }
        Task::none()
    }
}

#[cfg(test)]
#[path = "sheet_set_write_tests.rs"]
mod sheet_set_write_tests;

/// The default folder for new sheet set data: the user's Documents folder,
/// else the home folder.
fn dirs_next_documents() -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let documents = Path::new(&home).join("Documents");
    if documents.is_dir() {
        return documents.to_string_lossy().to_string();
    }
    home
}

/// Store fresh values for a drawing's sheet set fields (the fields keep them,
/// as when the reference updates them) and redraw the hosts that changed;
/// whether any did.
fn refresh_sheet_fields(scene: &mut crate::scene::Scene) -> bool {
    let changes: Vec<_> = crate::entities::field::refresh_sheet_set_fields(&mut scene.session.document)
        .into_iter()
        .map(|h| (h, crate::scene::ChangeKind::Modified))
        .collect();
    if !changes.is_empty() {
        scene.bump_entities(&changes);
    }
    !changes.is_empty()
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 300,
    dispatch: |app, cmd, i| app.dispatch_sheet_set_vars(cmd, i),
});
