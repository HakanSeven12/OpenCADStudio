use ocs_ui::ui::window::import_dialogs::file_name as file_name_of;
use ocs_survey::conform::csv_field as csv_escape;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use document::entities::{table::CellRange, TableBuilder};
use document::objects::{ClassObject, ClassObjectData, DataLink, DataLinkCustomData, ObjectType};
use document::types::{Handle, Vector3};
use document::{Document, EntityType};
use iced::Task;

use super::{Message, ModalKind, OpenCADStudio};
use crate::command::CadCommand;
use crate::ui::window::annotation_data::{
    DataExtractionField, DataExtractionState, DataLinkChoice, DataLinkField, ExtractionBegin,
    ExtractionPage, ExtractionSource, LinkPathType, LinkRange, TableInsertField, TableInsertion,
    TableSource,
};
use crate::ui::window::annotation_data::DataExtractionMsg;
use crate::ui::window::annotation_data::DataLinkMsg;

mod extraction;
pub(crate) use extraction::*;

mod extraction_dialog;

/// Where an attribute extraction keeps its settings file. DATAEXTRACTION
/// persists a `.dxex` next to the drawing; ATTEXT's settings are session-only.
enum ExtractionSettings {
    NextToDrawing,
    SessionOnly,
}

/// One extracted object: the name it is listed under and the value of every
/// property it offers.
#[derive(Clone)]
struct ExtractionRecord {
    name: String,
    values: BTreeMap<&'static str, String>,
}

// ── In-session picked-file registries (web) ───────────────────────────────
//
// The browser exposes no reusable filesystem path: a picked file's bytes exist
// only while the app keeps them. Both registries below hold those bytes (and
// what was parsed from them) keyed by the reference the drawing or wizard
// carries, following the image-model / PDF-raster pattern. Native builds never
// fill them — the real path stays readable — but the lookup and matching
// logic compiles everywhere so it stays unit-testable.

fn picked_sources() -> &'static Mutex<HashMap<String, Arc<Vec<u8>>>> {
    static SOURCES: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    SOURCES.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn extraction_documents() -> &'static Mutex<HashMap<String, Arc<Document>>> {
    static DOCUMENTS: OnceLock<Mutex<HashMap<String, Arc<Document>>>> = OnceLock::new();
    DOCUMENTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Lower-cased trailing component of a path-style reference. Links and wizard
/// sources carry whatever the author stored, so the file name — not the full
/// path — is the only component a re-picked file can be expected to match.
fn source_name_key(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Do two source references name the same file? Compares trailing components
/// case-insensitively (Windows paths are case-insensitive where the link was
/// authored, and the web has no path beyond the name at all).
fn same_source_name(a: &str, b: &str) -> bool {
    let (a, b) = (source_name_key(a), source_name_key(b));
    !a.is_empty() && a == b
}

/// Keep the bytes of a spreadsheet or settings file chosen through a picker.
/// Re-opening the link in-session re-reads these instead of demanding a new
/// pick; re-picking the same file overwrites the entry.
// Only the web registers sources (native re-reads the real file, so a file
// edited after picking is picked up); tests exercise the registry directly.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
/// Returns false when the registration REPLACED different bytes under the
/// same key — the browser hands back bare file names, so two distinct files
/// named alike collide and every reference to that name would silently read
/// the newer pick. Callers surface that to the user.
pub(crate) fn register_picked_source(path: &str, bytes: Arc<Vec<u8>>) -> bool {
    let mut cache = picked_sources()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let Some(old) = cache.get(path) else {
        cache.insert(path.to_string(), bytes);
        return true;
    };
    if old.as_slice() == bytes.as_slice() {
        return true;
    }
    // Refuse AND keep the old bytes: overwriting would silently retarget
    // every reference reading this name. The name is remembered so the
    // browse handlers can tell the user why their pick did nothing.
    take_last_collision().replace(file_name_of(path));
    false
}

/// The name whose re-pick was refused because different bytes are already
/// registered under it — the browse handler reports and clears it.
fn last_collision() -> &'static Mutex<Option<String>> {
    static LAST: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(None))
}

fn take_last_collision() -> std::sync::MutexGuard<'static, Option<String>> {
    last_collision()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

/// Bytes registered for this reference — exact key first, then any entry that
/// names the same file (the web fallback for links whose stored path is the
/// original author's, while the user picked only the bare file).
pub(crate) fn picked_source_bytes(path: &str) -> Option<Arc<Vec<u8>>> {
    let cache = picked_sources()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(bytes) = cache.get(path) {
        return Some(Arc::clone(bytes));
    }
    cache
        .iter()
        .find(|(key, _)| same_source_name(key, path))
        .map(|(_, bytes)| Arc::clone(bytes))
}

/// Keep a source drawing parsed at pick time, keyed by the name the wizard
/// lists. The extraction pipeline reads these on the web instead of calling
/// the path-based `load_file`.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn register_extraction_document(name: &str, document: Document) {
    extraction_documents()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(name.to_string(), Arc::new(document));
}

/// The parsed drawing registered under this source reference, matched by exact
/// key or by file name.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn extraction_document(path: &str) -> Option<Arc<Document>> {
    let cache = extraction_documents()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(document) = cache.get(path) {
        return Some(Arc::clone(document));
    }
    cache
        .iter()
        .find(|(key, _)| same_source_name(key, path))
        .map(|(_, document)| Arc::clone(document))
}

impl ExtractionRecord {
    fn value(&self, key: &str) -> String {
        self.values.get(key).cloned().unwrap_or_default()
    }
}

fn table_styles(doc: &Document) -> Vec<String> {
    let mut styles: Vec<String> = doc
        .objects.values().filter_map(|object| match object {
            ObjectType::TableStyle(style) => Some(style.name.clone()),
            _ => None,
        })
        .collect();
    styles.sort_by_key(|name| name.to_ascii_lowercase());
    styles.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    if styles.is_empty() {
        styles.push("Standard".into());
    }
    styles
}

/// Named-objects dictionary that holds the drawing's data links, keyed by
/// link name.
pub(crate) const DATA_LINK_DICTIONARY: &str = "ACAD_DATALINK";
/// Data adapter of spreadsheet links.
pub(crate) const EXCEL_LINK_ADAPTER: &str = "AcExcel";
/// Data adapter of the links a data extraction table keeps to its settings.
pub(crate) const EXTRACTION_LINK_ADAPTER: &str = "OpenCADStudio.DataExtraction.DataLinkAdapter";

/// Whether a link adapter is a data extraction one: ours, or the adapter
/// other extraction tools file their links under (`...DataExtraction.DxDataLinkAdapter`).
fn is_extraction_adapter(adapter: &str) -> bool {
    adapter == EXTRACTION_LINK_ADAPTER || adapter.ends_with(".DataExtraction.DxDataLinkAdapter")
}
/// Data-link option: keep a cached copy of the source data.
pub(crate) const LINK_OPTION_PERSIST_CACHE: i32 = 0x1;
/// Update-option bits.
pub(crate) const UPDATE_SKIP_FORMAT: i32 = 0x2_0000;
pub(crate) const UPDATE_ALLOW_SOURCE_UPDATE: i32 = 0x10_0000;
pub(crate) const UPDATE_SKIP_FORMAT_AFTER_FIRST: i32 = 0x100_0000;

/// Every data link of the drawing as `(name, handle)`: the entries of the
/// data-link dictionary first, then links stored outside it (older OpenCAD
/// drawings) under their description or file name.
pub(crate) fn data_link_entries(doc: &Document) -> Vec<(String, Handle)> {
    let mut entries = Vec::new();
    if let Some(dictionary) = data_link_dictionary(doc) {
        if let Some(ObjectType::Dictionary(dictionary)) = doc.objects.get(&dictionary) {
            for (name, handle) in &dictionary.entries {
                if data_link(doc, *handle).is_some() {
                    entries.push((name.clone(), *handle));
                }
            }
        }
    }
    for (handle, object) in &doc.objects {
        if let ObjectType::ClassObject(object) = object {
            if let ClassObjectData::DataLink(link) = &object.data {
                if !entries.iter().any(|(_, known)| known == handle) {
                    entries.push((link_fallback_name(link), *handle));
                }
            }
        }
    }
    entries
}

fn data_link_dictionary(doc: &Document) -> Option<Handle> {
    let Some(ObjectType::Dictionary(root)) = doc.objects.get(&doc.header.named_objects_dict_handle)
    else {
        return None;
    };
    root.get(DATA_LINK_DICTIONARY)
        .filter(|handle| matches!(doc.objects.get(handle), Some(ObjectType::Dictionary(_))))
}

fn link_fallback_name(link: &DataLink) -> String {
    if !link.description.trim().is_empty() && link.description != link.connection_string {
        return link.description.clone();
    }
    Path::new(&split_connection(&link.connection_string).0)
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "Data Link".into())
}

/// Stores a data link under `name` in the data-link dictionary (created when
/// the drawing has none) and returns its handle.
pub(crate) fn add_data_link(doc: &mut Document, name: &str, mut link: DataLink) -> Handle {
    stamp_data_link(&mut link);
    let handle = doc.allocate_handle();
    let mut object = ClassObject::new(ClassObjectData::DataLink(Box::new(link)));
    object.handle = handle;
    doc.objects.insert(handle, ObjectType::ClassObject(object));
    put_data_link_entry(doc, handle, name);
    handle
}

/// Files a link under `name` in the data-link dictionary, replacing the
/// entry it had, and makes the dictionary its owner.
fn put_data_link_entry(doc: &mut Document, handle: Handle, name: &str) {
    let dictionary = data_link_dictionary(doc).or_else(|| {
        let root = doc.header.named_objects_dict_handle;
        if !matches!(doc.objects.get(&root), Some(ObjectType::Dictionary(_))) {
            return None;
        }
        let dictionary_handle = doc.allocate_handle();
        let mut dictionary = document::objects::Dictionary::new();
        dictionary.handle = dictionary_handle;
        dictionary.owner = root;
        dictionary.hard_owner = true;
        dictionary.reactors = vec![root];
        doc.objects
            .insert(dictionary_handle, ObjectType::Dictionary(dictionary));
        if let Some(ObjectType::Dictionary(root)) = doc.objects.get_mut(&root) {
            root.add_entry(DATA_LINK_DICTIONARY, dictionary_handle);
        }
        Some(dictionary_handle)
    });
    let Some(dictionary) = dictionary else {
        return;
    };
    if let Some(ObjectType::Dictionary(entries)) = doc.objects.get_mut(&dictionary) {
        let old: Vec<String> = entries
            .entries
            .iter()
            .filter(|(_, h)| *h == handle)
            .map(|(key, _)| key.clone())
            .collect();
        for key in old {
            entries.set_entry_hard_owner(&key, false);
        }
        entries.entries.retain(|(_, h)| *h != handle);
        entries.add_entry(name, handle);
        entries.set_entry_hard_owner(name, true);
    }
    if let Some(ObjectType::ClassObject(object)) = doc.objects.get_mut(&handle) {
        object.owner = dictionary;
        object.reactors = vec![dictionary];
    }
}

/// The link's last-update time (UTC).
pub(crate) fn stamp_data_link(link: &mut DataLink) {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = elapsed.as_secs() as i64;
    let (year, month, day) = crate::patreon::civil_from_days(seconds.div_euclid(86_400));
    let of_day = seconds.rem_euclid(86_400);
    link.year = year as i16;
    link.month = month as i16;
    link.day = day as i16;
    link.hour = (of_day / 3_600) as i16;
    link.minute = (of_day / 60 % 60) as i16;
    link.second = (of_day % 60) as i16;
    link.millisecond = elapsed.subsec_millis() as i16;
}

/// Stamps the last-update time of the link at `handle`.
pub(crate) fn stamp_data_link_handle(doc: &mut Document, handle: Handle) {
    if let Some(link) = data_link_mut(doc, handle) {
        stamp_data_link(link);
    }
}

/// DXEVAL: the events that compare extraction tables with their data —
/// 1 open, 2 save, 4 plot, 8 publish, 16 eTransmit/archive — and 32 save,
/// 64 plot, 128 publish, 256 eTransmit/archive updating them without
/// asking. Kept in the drawing; 12 (plot and publish) until set.
pub(crate) fn dxeval(doc: &Document) -> i32 {
    crate::io::drawing_variable(doc, "DXEVAL")
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(12)
}

/// An extraction table whose data no longer matches the drawing.
#[derive(Debug, Clone)]
pub(crate) struct OutdatedExtraction {
    pub table: Handle,
    pub link: Handle,
    /// The settings file the extraction runs from.
    pub settings: String,
    /// What the table shows once updated: its title over the new data.
    pub rows: Vec<Vec<String>>,
}

/// The rows an extraction table shows from its data now, under its title
/// row; `None` when `link` is not an extraction link.
pub(crate) fn extraction_table_rows(
    doc: &Document,
    doc_path: Option<&Path>,
    table: Handle,
    link: Handle,
) -> Option<Result<Vec<Vec<String>>, String>> {
    let settings = extraction_link_settings(doc, link)?;
    Some(rerun_extraction(doc, doc_path, &settings).map(|rows| {
        let title = match doc.get_entity(table) {
            Some(EntityType::Table(table)) => table.cell_text(0, 0).unwrap_or_default().to_string(),
            _ => String::new(),
        };
        std::iter::once(vec![title]).chain(rows).collect()
    }))
}

/// The extraction tables of the drawing whose cells differ from what their
/// extraction gives now.
pub(crate) fn outdated_extraction_tables(
    doc: &Document,
    doc_path: Option<&Path>,
) -> Vec<OutdatedExtraction> {
    let mut outdated = Vec::new();
    for entity in doc.entities() {
        let EntityType::Table(table) = entity else {
            continue;
        };
        let Some(link) = table
            .rows
            .iter()
            .flat_map(|row| row.cells.iter())
            .find_map(|cell| cell.data_link_handle)
        else {
            continue;
        };
        let handle = entity.common().handle;
        let Some(Ok(rows)) = extraction_table_rows(doc, doc_path, handle, link) else {
            continue;
        };
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let current = table.row_count() == rows.len()
            && table.column_count() == columns
            && rows.iter().enumerate().all(|(r, values)| {
                (0..columns).all(|c| {
                    table.cell_text(r, c).unwrap_or_default()
                        == values.get(c).map(String::as_str).unwrap_or("")
                })
            });
        if !current {
            outdated.push(OutdatedExtraction {
                table: handle,
                link,
                settings: extraction_link_settings(doc, link).unwrap_or_default(),
                rows,
            });
        }
    }
    outdated
}

/// Renames a link (filing it in the dictionary when it was outside it).
fn rename_data_link(doc: &mut Document, handle: Handle, name: &str) {
    put_data_link_entry(doc, handle, name);
}

/// Removes a link and its dictionary entry.
fn remove_data_link(doc: &mut Document, handle: Handle) {
    if let Some(dictionary) = data_link_dictionary(doc) {
        if let Some(ObjectType::Dictionary(entries)) = doc.objects.get_mut(&dictionary) {
            entries.entries.retain(|(_, h)| *h != handle);
        }
    }
    doc.objects.remove(&handle);
}

/// Splits a spreadsheet connection string `file!sheet!range` (or
/// `file!named-range`) into the file and the parts after it.
pub(crate) fn split_connection(connection: &str) -> (String, Vec<String>) {
    let name_start = connection.rfind(['/', '\\']).map_or(0, |at| at + 1);
    match connection[name_start..].find('!') {
        Some(at) => {
            let split = name_start + at;
            (
                connection[..split].to_string(),
                connection[split + 1..]
                    .split('!')
                    .map(str::to_string)
                    .collect(),
            )
        }
        None => (connection.to_string(), Vec::new()),
    }
}

/// Builds the connection string of a spreadsheet link.
fn join_connection(path: &str, sheet: &str, kind: LinkRange, range: Option<&str>) -> String {
    let range = range.map(str::trim).filter(|value| !value.is_empty());
    match (kind, range) {
        (LinkRange::NamedRange, Some(name)) => format!("{path}!{name}"),
        (LinkRange::CellRange, Some(cells)) if !sheet.trim().is_empty() => {
            format!("{path}!{}!{cells}", sheet.trim())
        }
        _ if !sheet.trim().is_empty() => format!("{path}!{}", sheet.trim()),
        _ => path.to_string(),
    }
}

fn resolve_link_path(doc: &Document, link: &DataLink) -> PathBuf {
    let stored = PathBuf::from(split_connection(&link.connection_string).0);
    if stored.is_absolute() || link.path_option == 1 {
        return stored;
    }
    doc.source_path
        .as_deref()
        .map(Path::new)
        .and_then(Path::parent)
        .map(|parent| parent.join(&stored))
        .unwrap_or(stored)
}

/// What a link takes from its source, as the manager describes it.
fn link_details(doc: &Document, link: &DataLink) -> String {
    if is_extraction_adapter(&link.data_adapter) {
        return crate::t!("Data extraction settings").into_owned();
    }
    let (sheet, kind, range) = link_selection(doc, link);
    let sheet = sheet.unwrap_or_default();
    match (kind, range) {
        (LinkRange::NamedRange, Some(name)) => crate::tf!("Named range: {name}").into_owned(),
        (LinkRange::CellRange, Some(cells)) => crate::tf!("Range: {sheet}!{cells}").into_owned(),
        _ => crate::tf!("Entire sheet: {sheet}").into_owned(),
    }
}

fn data_link_choices(doc: &Document) -> Vec<DataLinkChoice> {
    let mut links = data_link_entries(doc)
        .into_iter()
        .filter_map(|(name, handle)| {
            let link = data_link(doc, handle)?;
            let path = resolve_link_path(doc, link);
            let path_text = path.to_string_lossy().into_owned();
            // The web has no filesystem: a link is valid when its
            // picked bytes are still registered in-session.
            let valid = (crate::servers::allowed(&path_text) && path.is_file())
                || picked_source_bytes(&path_text).is_some();
            Some(DataLinkChoice {
                handle,
                name,
                path: path_text,
                details: link_details(doc, link),
                valid,
            })
        })
        .collect::<Vec<_>>();
    links.sort_by_key(|link| link.name.to_ascii_lowercase());
    links
}

fn data_link(doc: &Document, handle: Handle) -> Option<&DataLink> {
    match doc.objects.get(&handle) {
        Some(ObjectType::ClassObject(object)) => match &object.data {
            ClassObjectData::DataLink(link) => Some(link),
            _ => None,
        },
        _ => None,
    }
}

fn data_link_mut(doc: &mut Document, handle: Handle) -> Option<&mut DataLink> {
    match doc.objects.get_mut(&handle) {
        Some(ObjectType::ClassObject(object)) => match &mut object.data {
            ClassObjectData::DataLink(link) => Some(link),
            _ => None,
        },
        _ => None,
    }
}

fn column_index(text: &str) -> Option<usize> {
    let mut value = 0usize;
    let mut any = false;
    for byte in text.trim().bytes() {
        if !byte.is_ascii_alphabetic() {
            break;
        }
        any = true;
        value = value
            .checked_mul(26)?
            .checked_add((byte.to_ascii_uppercase() - b'A' + 1) as usize)?;
    }
    any.then_some(value.saturating_sub(1))
}

fn cell_ref(text: &str) -> Option<(usize, usize)> {
    let split = text.find(|c: char| c.is_ascii_digit())?;
    let column = column_index(&text[..split])?;
    let row = text[split..].trim().parse::<usize>().ok()?.checked_sub(1)?;
    Some((row, column))
}

fn crop_range(rows: Vec<Vec<String>>, range: &str) -> Result<Vec<Vec<String>>, String> {
    crop_range_at(rows, range, (0, 0))
}

/// The cells of `range` out of `rows`, whose first cell is the cell of the
/// sheet at `first` (row and column, from 0): the rows read from a workbook
/// sheet start at its first used cell, which need not be A1.
fn crop_range_at(
    rows: Vec<Vec<String>>,
    range: &str,
    first: (usize, usize),
) -> Result<Vec<Vec<String>>, String> {
    let (start, end) = range.split_once(':').unwrap_or((range, range));
    let (Some((r0, c0)), Some((r1, c1))) = (cell_ref(start), cell_ref(end)) else {
        return Err(crate::t!("Enter a valid cell range such as A1:D10.").into_owned());
    };
    let (r0, r1) = (r0.min(r1), r0.max(r1));
    let (c0, c1) = (c0.min(c1), c0.max(c1));
    // The row axis is bounded by the file (skip/take over real rows); the
    // column axis was not — `A1:ZZZZZZ1` parses fine and then collected one
    // String per column (~308 M slots per row, OOM). Columns past the widest
    // row are empty in every row, so clamp the window to the data width.
    // Rows and columns before the sheet's first cell are empty in every row
    // too: the window starts at that cell at the earliest.
    let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
    let (top, left) = first;
    let rows_from = r0.saturating_sub(top);
    let rows_to = (r1 + 1).saturating_sub(top);
    let columns_from = c0.saturating_sub(left);
    let columns_to = (c1 + 1).saturating_sub(left).min(widest);
    Ok(rows
        .into_iter()
        .skip(rows_from)
        .take(rows_to.saturating_sub(rows_from))
        .map(|row| {
            (columns_from..columns_to)
                .map(|column| row.get(column).cloned().unwrap_or_default())
                .collect()
        })
        .collect())
}

/// A drawing's data link can name a file on a server.
fn check_server(path: &Path) -> Result<(), String> {
    let path = path.to_string_lossy();
    if crate::servers::allowed(&path) {
        return Ok(());
    }
    let names = crate::servers::server_of(&path).unwrap_or_default();
    Err(crate::tf!("Files on {names} were not loaded: the server is not allowed.").into_owned())
}

fn workbook_metadata(path: &Path) -> Result<(Vec<String>, Vec<String>), String> {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "csv" || ext == "txt" {
        return Ok((Vec::new(), Vec::new()));
    }
    if let Some(bytes) = picked_source_bytes(&path.to_string_lossy()) {
        return workbook_metadata_bytes(&bytes);
    }
    if cfg!(target_arch = "wasm32") {
        return Err(
            crate::t!("Pick the file again to load its contents in the browser.").into_owned(),
        );
    }
    check_server(path)?;
    use calamine::{open_workbook_auto, Reader};
    let workbook = open_workbook_auto(path).map_err(|error| error.to_string())?;
    let sheets = workbook.sheet_names();
    let names = workbook
        .defined_names()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    Ok((sheets, names))
}

/// Sheet and defined-name catalog read straight from bytes (a picked file on
/// the web, where no path exists to reopen).
fn workbook_metadata_bytes(bytes: &[u8]) -> Result<(Vec<String>, Vec<String>), String> {
    use calamine::{open_workbook_auto_from_rs, Reader};
    let workbook =
        open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    let sheets = workbook.sheet_names();
    let names = workbook
        .defined_names()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    Ok((sheets, names))
}

/// Rows of the first sheet of a workbook held in memory (no path to reopen).
pub(crate) fn workbook_first_sheet_rows(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    use calamine::open_workbook_auto_from_rs;
    let mut workbook =
        open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    workbook_rows(&mut workbook, None, LinkRange::EntireSheet, None).map(|(rows, _)| rows)
}

fn named_range_target(formula: &str) -> Option<(String, String)> {
    let formula = formula.trim().trim_start_matches('=');
    let (sheet, range) = formula.rsplit_once('!')?;
    let sheet = sheet.trim().trim_matches('\'').replace("''", "'");
    let range = range.replace('$', "");
    (!sheet.is_empty() && !range.is_empty()).then_some((sheet, range))
}

/// Read the text of a CSV/TXT (or settings) source: registered picked bytes
/// first, then the native filesystem. On the web an unregistered path has
/// nothing behind it, so it asks for the pick instead of failing on I/O.
fn read_text_source(path: &Path) -> Result<String, String> {
    if let Some(bytes) = picked_source_bytes(&path.to_string_lossy()) {
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    if cfg!(target_arch = "wasm32") {
        return Err(
            crate::t!("Pick the file again to load its contents in the browser.").into_owned(),
        );
    }
    check_server(path)?;
    std::fs::read_to_string(path).map_err(|error| error.to_string())
}

/// Sheet selection + range resolution shared by the path- and bytes-based
/// workbook readers. Returns the raw rows and the cell range to crop to, if
/// any.
fn workbook_rows<RS: std::io::Read + std::io::Seek>(
    workbook: &mut calamine::Sheets<RS>,
    sheet: Option<&str>,
    range_kind: LinkRange,
    range_value: Option<&str>,
) -> Result<(Vec<Vec<String>>, Option<String>), String> {
    use calamine::Reader;
    let (selected_sheet, cell_range) = if range_kind == LinkRange::NamedRange {
        let name = range_value
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| crate::t!("Select a named range.").into_owned())?;
        let formula = workbook
            .defined_names()
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
            .map(|(_, formula)| formula.clone())
            .ok_or_else(|| crate::t!("The named range was not found.").into_owned())?;
        named_range_target(&formula).ok_or_else(|| {
            crate::t!("The named range does not refer to a worksheet cell range.").into_owned()
        })?
    } else {
        let selected_sheet = sheet
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .or_else(|| workbook.sheet_names().first().cloned())
            .ok_or_else(|| crate::t!("The spreadsheet contains no worksheets.").into_owned())?;
        let range = (range_kind == LinkRange::CellRange)
            .then_some(range_value)
            .flatten()
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_default();
        (selected_sheet, range)
    };
    let data = workbook
        .worksheet_range(&selected_sheet)
        .map_err(|error| error.to_string())?;
    let rows: Vec<Vec<String>> = data
        .rows()
        .map(|row| row.iter().map(ToString::to_string).collect())
        .collect();
    if cell_range.is_empty() {
        return Ok((rows, None));
    }
    // The sheet's rows start at its first used cell, which need not be A1:
    // the range is taken from where the cells are on the sheet.
    let first = data
        .start()
        .map_or((0, 0), |(row, column)| (row as usize, column as usize));
    Ok((crop_range_at(rows, &cell_range, first)?, None))
}

pub(crate) fn read_tabular_file(
    path: &Path,
    sheet: Option<&str>,
    range_kind: LinkRange,
    range_value: Option<&str>,
) -> Result<Vec<Vec<String>>, String> {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (rows, cell_range) = if ext == "csv" || ext == "txt" {
        if range_kind == LinkRange::NamedRange {
            return Err(crate::t!("Named ranges require a spreadsheet file.").into_owned());
        }
        (
            crate::app::commands::display::parse_csv_table(&read_text_source(path)?),
            (range_kind == LinkRange::CellRange)
                .then_some(range_value)
                .flatten()
                .map(str::to_string),
        )
    } else if let Some(bytes) = picked_source_bytes(&path.to_string_lossy()) {
        use calamine::open_workbook_auto_from_rs;
        let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes.as_slice()))
            .map_err(|error| error.to_string())?;
        workbook_rows(&mut workbook, sheet, range_kind, range_value)?
    } else if cfg!(target_arch = "wasm32") {
        return Err(
            crate::t!("Pick the file again to load its contents in the browser.").into_owned(),
        );
    } else {
        check_server(path)?;
        use calamine::open_workbook_auto;
        let mut workbook = open_workbook_auto(path).map_err(|error| error.to_string())?;
        workbook_rows(&mut workbook, sheet, range_kind, range_value)?
    };
    let rows = match cell_range
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        Some(value) => crop_range(rows, value)?,
        None => rows,
    };
    if rows.is_empty() || rows.iter().all(Vec::is_empty) {
        Err(crate::t!("The selected data source is empty.").into_owned())
    } else {
        Ok(rows)
    }
}

/// The drawing's table styles, as the table commands pick them.
fn table_style_choices(doc: &Document) -> Vec<crate::modules::annotate::table_cmd::StyleChoice> {
    let mut styles: Vec<_> = doc
        .objects
        .iter()
        .filter_map(|(handle, object)| match object {
            ObjectType::TableStyle(style) => {
                // A style with only its three rows still names its title,
                // header and data cell styles.
                let mut style_copy = style.clone();
                style_copy.ensure_cell_styles(|row| {
                    row.text_style_handle
                        .or_else(|| doc.text_styles.get(&row.text_style_name).map(|s| s.handle))
                        .unwrap_or(document::Handle::NULL)
                });
                Some(crate::modules::annotate::table_cmd::StyleChoice {
                    name: style.name.clone(),
                    handle: *handle,
                    style: *(style_copy),
                    template: (style.template().and_then(|template| {
                        match doc.objects.get(&template) {
                            Some(ObjectType::TableTemplate(table)) => Some(table.clone()),
                            _ => None,
                        }
                    })).map(|b| *b),
                })
            }
            _ => None,
        })
        .collect();
    styles.sort_by_key(|choice| choice.name.to_ascii_lowercase());
    styles
}

/// The drawing's current table style, or its first one when the current
/// name picks none.
pub(in crate::app) fn current_table_style(
    doc: &Document,
) -> Option<crate::modules::annotate::table_cmd::StyleChoice> {
    let mut styles = table_style_choices(doc);
    let current = styles
        .iter()
        .position(|choice| {
            choice
                .name
                .eq_ignore_ascii_case(&doc.header.current_table_style_name)
        })
        .unwrap_or(0);
    (current < styles.len()).then(|| styles.swap_remove(current))
}

/// A table at `point` sized by the current table style's text: a header
/// row and `data_rows` rows as the TABLE command sizes them, the columns at
/// `widths` (for the 0.18 default text, scaled with the style's), no title
/// row and data rows centred, as COUNTTABLE writes them.
pub(in crate::app) fn styled_grid_table(
    doc: &Document,
    point: [f64; 3],
    data_rows: usize,
    widths: &[f64],
) -> document::entities::Table {
    let style = current_table_style(doc);
    let heights = crate::modules::annotate::table_cmd::row_heights_for(
        style.as_ref().map(|c| &c.style),
        ["Header", "Data", "Data"],
        false,
        true,
        data_rows,
        1,
    );
    let data_height = heights.last().copied().unwrap_or(0.36);
    let k = (data_height / 0.36).max(1e-6);
    let mut table = TableBuilder::new(data_rows + 1, widths.len())
        .at(Vector3::new(point[0], point[1], point[2]))
        .row_height(data_height)
        .column_width(widths.first().copied().unwrap_or(1.0) * k)
        .build();
    for (column, width) in widths.iter().enumerate().skip(1) {
        table.set_column_width(column, width * k);
    }
    for (row, h) in table.rows.iter_mut().zip(&heights) {
        row.height = *h;
    }
    table.table_style_handle = style.map(|c| c.handle);
    table.value_flags = 22;
    table.legacy_style_override = Some(document::entities::table::LegacyTableStyleOverride {
        flags: 0x10001,
        title_suppressed: Some(true),
        row_alignments: vec![5],
        ..Default::default()
    });
    table
}

/// Marks a [`styled_grid_table`]'s cells as written: header cells without
/// overrides, data cells centred.
pub(in crate::app) fn finish_grid_cells(table: &mut document::entities::Table) {
    for (r, row) in table.rows.iter_mut().enumerate() {
        for cell in &mut row.cells {
            if let Some(content) = cell.contents.first_mut().filter(|c| c.value.flags != 1) {
                content.value.flags = 6;
            }
            if r == 0 {
                cell.flag = 0x40000;
            } else {
                cell.flag = 0x40001;
                let mut style = document::entities::CellStyle::new();
                style.override_flags = 0x01;
                style.alignment = 5;
                cell.style = Some(style);
            }
        }
    }
}

/// The table PASTESPEC places for `cells`: data rows in the current table
/// style at the column width TABLE uses, as after typing the cells — text
/// read as their data type, each row as high as its wrapped text needs.
pub(in crate::app) fn pasted_table(
    doc: &Document,
    cells: &[Vec<String>],
) -> document::entities::Table {
    use crate::modules::annotate::table_cmd;
    let style = current_table_style(doc);
    let width = table_cmd::session().cell_width(doc.header.measurement == 1);
    let mut table = table_cmd::data_table(style.as_ref(), cells, width);
    crate::entities::table::settle_table(&mut table, doc);
    table
}

fn table_style_handle(doc: &Document, name: &str) -> Option<Handle> {
    doc.objects
        .iter()
        .find_map(|(handle, object)| match object {
            ObjectType::TableStyle(style) if style.name.eq_ignore_ascii_case(name) => Some(*handle),
            _ => None,
        })
}

fn build_table(
    rows: &[Vec<String>],
    style: Option<Handle>,
    title: Option<&str>,
) -> document::entities::Table {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let title_rows = usize::from(title.is_some_and(|value| !value.trim().is_empty()));
    let mut table = TableBuilder::new(rows.len().max(1) + title_rows, columns)
        .at(Vector3::new(0.0, 0.0, 0.0))
        .row_height(0.5)
        .column_width(2.0)
        .build();
    table.table_style_handle = style;
    if let Some(title) = title.filter(|value| !value.trim().is_empty()) {
        table.set_cell_text(0, 0, title);
        if columns > 1 {
            table.merge_cells(CellRange::new(0, 0, 0, columns - 1));
        }
    }
    for (row_index, row) in rows.iter().enumerate() {
        for (column_index, value) in row.iter().enumerate() {
            table.set_cell_text(row_index + title_rows, column_index, value);
        }
    }
    table
}

/// The sheet, range kind and range a link reads: from its connection string,
/// or from the custom data older OpenCAD drawings kept them in.
fn link_selection(doc: &Document, link: &DataLink) -> (Option<String>, LinkRange, Option<String>) {
    let mut sheet = None;
    let mut kind = LinkRange::EntireSheet;
    let mut range = None;
    let mut legacy = false;
    for item in &link.custom_data {
        if let Some(value) = item.value.strip_prefix("sheet:") {
            legacy = true;
            sheet = (!value.is_empty()).then(|| value.to_string());
        } else if let Some(value) = item.value.strip_prefix("range-kind:") {
            legacy = true;
            kind = if value.eq_ignore_ascii_case("named") {
                LinkRange::NamedRange
            } else if value.eq_ignore_ascii_case("cell") {
                LinkRange::CellRange
            } else {
                LinkRange::EntireSheet
            };
        } else if let Some(value) = item.value.strip_prefix("range:") {
            legacy = true;
            range = (!value.is_empty()).then(|| value.to_string());
            if kind == LinkRange::EntireSheet {
                kind = LinkRange::CellRange;
            }
        }
    }
    if legacy {
        return (sheet, kind, range);
    }
    let (_, parts) = split_connection(&link.connection_string);
    match parts.as_slice() {
        [] => (None, LinkRange::EntireSheet, None),
        [sheet, cells, ..] => (
            Some(sheet.clone()),
            LinkRange::CellRange,
            Some(cells.clone()),
        ),
        [single] => {
            // One part names a sheet, or a named range when the workbook has
            // no sheet by that name.
            let sheets = workbook_metadata(&resolve_link_path(doc, link))
                .map(|(sheets, _)| sheets)
                .unwrap_or_default();
            if sheets.is_empty() || sheets.iter().any(|name| name.eq_ignore_ascii_case(single)) {
                (Some(single.clone()), LinkRange::EntireSheet, None)
            } else {
                (None, LinkRange::NamedRange, Some(single.clone()))
            }
        }
    }
}

/// Spreadsheet-link settings as the manager edits them.
pub(crate) struct SpreadsheetLinkSettings<'a> {
    pub path: &'a str,
    pub stored_path: &'a str,
    pub sheet: &'a str,
    pub kind: LinkRange,
    pub range: Option<&'a str>,
    pub path_option: i16,
    pub allow_write: bool,
    pub use_source_formatting: bool,
    pub keep_source_formatting: bool,
}

/// Writes spreadsheet-link settings into a link: the file, sheet and range in
/// the connection string, the editing options in the update options.
pub(crate) fn set_spreadsheet_link(link: &mut DataLink, settings: &SpreadsheetLinkSettings) {
    link.data_adapter = EXCEL_LINK_ADAPTER.into();
    link.description.clear();
    link.tooltip = settings.path.to_string();
    link.connection_string = join_connection(
        settings.stored_path,
        settings.sheet,
        settings.kind,
        settings.range,
    );
    link.path_option = settings.path_option;
    link.option = LINK_OPTION_PERSIST_CACHE;
    link.flags = 1;
    let mut update = 0;
    if !settings.use_source_formatting {
        update |= UPDATE_SKIP_FORMAT;
    }
    if settings.allow_write {
        update |= UPDATE_ALLOW_SOURCE_UPDATE;
    }
    if !settings.keep_source_formatting {
        update |= UPDATE_SKIP_FORMAT_AFTER_FIRST;
    }
    link.update_option = update;
    link.status_flags = 0;
    link.update_status.clear();
    link.custom_data.retain(|item| {
        !(item.value.starts_with("sheet:")
            || item.value.starts_with("range-kind:")
            || item.value.starts_with("range:"))
    });
}

/// Lists an object a link feeds among the link's connected objects.
pub(crate) fn connect_data_link(doc: &mut Document, link: Handle, target: Handle) {
    if let Some(link) = data_link_mut(doc, link) {
        if !link.custom_data.iter().any(|item| item.target == target) {
            link.custom_data.push(DataLinkCustomData {
                target,
                value: String::new(),
            });
        }
    }
}

/// The link a data extraction table keeps to its settings file, named
/// `Data Extraction - <file>`.
pub(crate) fn add_extraction_link(doc: &mut Document, settings: &str) -> Handle {
    let file = Path::new(settings)
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| settings.to_string());
    let stem = Path::new(&file)
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.clone());
    let base = format!("Data Extraction - {file}");
    let names = data_link_entries(doc);
    let mut name = base.clone();
    let mut n = 1;
    while names
        .iter()
        .any(|(known, _)| known.eq_ignore_ascii_case(&name))
    {
        n += 1;
        name = format!("{base} ({n})");
    }
    let link = DataLink {
        data_adapter: EXTRACTION_LINK_ADAPTER.into(),
        tooltip: format!("Created from Data Extraction:\r\n{stem}"),
        connection_string: settings.to_string(),
        option: LINK_OPTION_PERSIST_CACHE,
        update_option: UPDATE_SKIP_FORMAT,
        flags: 1,
        path_option: 5,
        ..DataLink::default()
    };
    add_data_link(doc, &name, link)
}

/// The settings file of a data extraction link.
pub(crate) fn extraction_link_settings(doc: &Document, handle: Handle) -> Option<String> {
    data_link(doc, handle)
        .filter(|link| is_extraction_adapter(&link.data_adapter))
        .map(|link| link.connection_string.clone())
}

/// Whether the link lets tables write their data back to the source.
pub(crate) fn data_link_allows_write(doc: &Document, handle: Handle) -> bool {
    data_link(doc, handle).is_some_and(|link| link.update_option & UPDATE_ALLOW_SOURCE_UPDATE != 0)
}

fn read_link_rows(doc: &Document, link: &DataLink) -> Result<Vec<Vec<String>>, String> {
    let (sheet, kind, range) = link_selection(doc, link);
    read_tabular_file(
        &resolve_link_path(doc, link),
        sheet.as_deref(),
        kind,
        range.as_deref(),
    )
}

pub(crate) fn read_data_link(doc: &Document, handle: Handle) -> Result<Vec<Vec<String>>, String> {
    let link = data_link(doc, handle)
        .ok_or_else(|| crate::t!("The data link no longer exists.").into_owned())?;
    read_link_rows(doc, link)
}

pub(crate) fn data_link_write_path(doc: &Document, handle: Handle) -> Result<PathBuf, String> {
    let link = data_link(doc, handle)
        .ok_or_else(|| crate::t!("The data link no longer exists.").into_owned())?;
    if link.update_option & UPDATE_ALLOW_SOURCE_UPDATE == 0 {
        return Err(crate::t!("Writing to this data link is disabled.").into_owned());
    }
    let path = resolve_link_path(doc, link);
    check_server(&path)?;
    let writable = path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| {
            value.eq_ignore_ascii_case("csv") || value.eq_ignore_ascii_case("txt")
        });
    if !writable {
        return Err(
            crate::t!("Writing linked data is supported for CSV and text sources.").into_owned(),
        );
    }
    Ok(path)
}

impl OpenCADStudio {
    fn reset_annotation_modal(&mut self, modal: ModalKind) {
        self.active_modal = Some(modal);
        self.reset_modal_geometry();
    }

    pub(super) fn open_table_insert(&mut self) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let styles = table_styles(doc);
        let current = doc.header.current_table_style_name.clone();
        let links = data_link_choices(doc);
        self.table_edit_ui.table_insert.styles = styles;
        self.table_edit_ui.table_insert.style = current;
        self.table_edit_ui.table_insert.links = links;
        self.table_edit_ui.table_insert.link = self.table_edit_ui.table_insert.links.first().cloned();
        let saved = *crate::modules::annotate::table_cmd::session();
        let state = &mut self.table_edit_ui.table_insert;
        state.columns = saved.columns.to_string();
        state.data_rows = saved.data_rows.to_string();
        state.column_width = crate::entities::common::format_length(
            saved.cell_width(self.tabs[i].scene.session.document.header.measurement == 1),
        );
        state.row_height = saved.row_lines.to_string();
        state.insertion = if saved.window {
            TableInsertion::Window
        } else {
            TableInsertion::Point
        };
        state.columns_fixed = saved.columns_fixed;
        state.rows_fixed = saved.rows_fixed;
        self.table_edit_ui.table_insert.error.clear();
        self.refresh_table_insert_cell_styles();
        self.reset_annotation_modal(ModalKind::InsertTable);
    }

    /// -TABLE: the table settings on the command line.
    pub(super) fn start_command_line_table(&mut self) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let styles = table_style_choices(doc);
        let current = styles
            .iter()
            .find(|choice| {
                choice
                    .name
                    .eq_ignore_ascii_case(&doc.header.current_table_style_name)
            })
            .or(styles.first())
            .cloned();
        let links = data_link_choices(doc)
            .into_iter()
            .map(|choice| (choice.name, choice.handle))
            .collect();
        let command = crate::modules::annotate::table_cmd::TableCommand::command_line(
            current,
            styles,
            links,
            doc.header.measurement == 1,
        );
        self.command_line.push_output(&command.status_line());
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// -TABLE's data Link option: `<link handle> <table style>`.
    pub(super) fn place_command_line_link_table(&mut self, args: &str) {
        let i = self.active_tab;
        let (handle, style) = args.split_once(' ').unwrap_or((args, ""));
        let doc = &self.tabs[i].scene.session.document;
        let Some((handle, link)) = u64::from_str_radix(handle.trim(), 16)
            .ok()
            .map(Handle::new)
            .and_then(|handle| data_link(doc, handle).map(|link| (handle, link)))
        else {
            self.command_line
                .push_error(crate::t!("Data link not found.").as_ref());
            return;
        };
        let rows = match read_link_rows(doc, link) {
            Ok(rows) => rows,
            Err(error) => {
                self.command_line.push_error(&error);
                return;
            }
        };
        let table = build_table(&rows, table_style_handle(doc, style.trim()), None);
        let command =
            crate::modules::annotate::data_link::DataLinkPlaceCommand::existing_from_table(
                table, handle, "-TABLE",
            );
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// PASTESPEC's Link format: read the cells a copied range was copied
    /// from and go on as DATALINK does with a table of them — the table is
    /// linked to those cells of the file when it is placed.
    pub(in crate::app) fn place_linked_table(
        &mut self,
        source: crate::sys::clipboard_link::SourceLink,
    ) {
        let i = self.active_tab;
        let rows = match read_tabular_file(
            Path::new(&source.file),
            Some(&source.sheet),
            LinkRange::CellRange,
            Some(&source.cells),
        ) {
            Ok(rows) => rows,
            Err(error) => {
                self.command_line
                    .push_error(crate::tf!("PASTESPEC: {error}").as_ref());
                return;
            }
        };
        let table = pasted_table(&self.tabs[i].scene.session.document, &rows);
        let command = crate::modules::annotate::data_link::DataLinkPlaceCommand::of_cells(
            table,
            &source.file,
            &source.sheet,
            &source.cells,
        );
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.push_ucs_to_cmd(i);
    }

    pub(super) fn open_data_link_manager(&mut self, from_table: bool) {
        self.data_links.data_link_parent_table = from_table;
        self.refresh_data_link_manager(None);
        self.data_links.data_link_manager.editing = false;
        self.data_links.data_link_manager.status.clear();
        self.reset_annotation_modal(ModalKind::DataLinkManager);
    }

    fn refresh_data_link_manager(&mut self, selected: Option<Handle>) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let links = data_link_choices(doc);
        let selected = selected
            .and_then(|handle| links.iter().find(|value| value.handle == handle).cloned())
            .or_else(|| {
                self.data_links.data_link_manager.selected.as_ref().and_then(|old| {
                    links
                        .iter()
                        .find(|value| value.handle == old.handle)
                        .cloned()
                })
            })
            .or_else(|| links.first().cloned());
        let preview = selected
            .as_ref()
            .and_then(|choice| data_link(doc, choice.handle))
            .and_then(|link| read_link_rows(doc, link).ok())
            .unwrap_or_default();
        self.data_links.data_link_manager.links = links;
        self.data_links.data_link_manager.selected = selected;
        self.data_links.data_link_manager.preview = preview;
    }

    pub(super) fn on_table_insert_style(&mut self, style: String) -> Task<Message> {
        self.table_edit_ui.table_insert.style = style;
        self.refresh_table_insert_cell_styles();
        Task::none()
    }

    /// The user cell styles of the Insert Table dialog's style, for its row
    /// cell style lists.
    pub(in crate::app) fn refresh_table_insert_cell_styles(&mut self) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let style = table_style_choices(doc)
            .into_iter()
            .find(|choice| choice.name.eq_ignore_ascii_case(&self.table_edit_ui.table_insert.style));
        self.table_edit_ui.table_insert.template = style.as_ref().and_then(|choice| {
            let template = choice.template.as_ref()?;
            let width = template.columns.first().map_or(0.0, |c| c.width);
            Some((
                crate::entities::common::format_length(width),
                "1".to_string(),
            ))
        });
        if self.table_edit_ui.table_insert.template.is_some() {
            self.table_edit_ui.table_insert.insertion = TableInsertion::Point;
        }
        self.table_edit_ui.table_insert.template_options =
            *crate::modules::annotate::table_cmd::template_options();
        self.table_edit_ui.table_insert.cell_styles = style.map_or_else(Vec::new, |choice| {
            choice
                .style
                .cell_styles()
                .filter(|cell| !document::objects::is_row_cell_style(&cell.name))
                .map(|cell| cell.name.clone())
                .collect()
        });
    }

    pub(super) fn on_table_insert_field(&mut self, field: TableInsertField) -> Task<Message> {
        match field {
            TableInsertField::Style(value) => {
                self.table_edit_ui.table_insert.style = value;
                self.refresh_table_insert_cell_styles();
            }
            TableInsertField::Source(value) => self.table_edit_ui.table_insert.source = value,
            TableInsertField::Link(value) => self.table_edit_ui.table_insert.link = Some(value),
            TableInsertField::Insertion(value) => self.table_edit_ui.table_insert.insertion = value,
            TableInsertField::Columns(value) => self.table_edit_ui.table_insert.columns = value,
            TableInsertField::DataRows(value) => self.table_edit_ui.table_insert.data_rows = value,
            TableInsertField::ColumnWidth(value) => self.table_edit_ui.table_insert.column_width = value,
            TableInsertField::RowHeight(value) => self.table_edit_ui.table_insert.row_height = value,
            TableInsertField::Preview(value) => self.table_edit_ui.table_insert.preview = value,
            TableInsertField::ColumnsFixed(value) => self.table_edit_ui.table_insert.columns_fixed = value,
            TableInsertField::RowsFixed(value) => self.table_edit_ui.table_insert.rows_fixed = value,
            TableInsertField::FirstRowStyle(value) => self.table_edit_ui.table_insert.first_row_style = value,
            TableInsertField::SecondRowStyle(value) => self.table_edit_ui.table_insert.second_row_style = value,
            TableInsertField::OtherRowStyle(value) => self.table_edit_ui.table_insert.other_row_style = value,
            TableInsertField::ExtraColumns(value) => self.table_edit_ui.table_insert.extra_columns = value,
            TableInsertField::ExtraRows(value) => self.table_edit_ui.table_insert.extra_rows = value,
            TableInsertField::TemplateOption(index, on) => {
                let o = &mut self.table_edit_ui.table_insert.template_options;
                *match index {
                    0 => &mut o.label_text,
                    1 => &mut o.data_text,
                    2 => &mut o.formulas,
                    3 => &mut o.fields,
                    4 => &mut o.data_links,
                    5 => &mut o.blocks,
                    _ => &mut o.cell_style_overrides,
                } = on;
            }
        }
        self.table_edit_ui.table_insert.error.clear();
        Task::none()
    }

    pub(super) fn on_table_insert_apply(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.table_edit_ui.table_insert.source == TableSource::DataExtraction {
            self.open_data_extraction();
            return Task::none();
        }
        if self.table_edit_ui.table_insert.source == TableSource::DataLink {
            let Some(choice) = self.table_edit_ui.table_insert.link.clone() else {
                self.table_edit_ui.table_insert.error = crate::t!("Select a data link.").into_owned();
                return Task::none();
            };
            let doc = &self.tabs[i].scene.session.document;
            let Some(link) = data_link(doc, choice.handle) else {
                self.table_edit_ui.table_insert.error =
                    crate::t!("The selected data link no longer exists.").into_owned();
                return Task::none();
            };
            let rows = match read_link_rows(doc, link) {
                Ok(rows) => rows,
                Err(error) => {
                    self.table_edit_ui.table_insert.error = error;
                    return Task::none();
                }
            };
            let table = build_table(
                &rows,
                table_style_handle(doc, &self.table_edit_ui.table_insert.style),
                None,
            );
            let command =
                crate::modules::annotate::data_link::DataLinkPlaceCommand::existing_from_table(
                    table,
                    choice.handle,
                    "TABLE",
                );
            self.active_modal = None;
            self.reset_modal_geometry();
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return Task::none();
        }
        // A style with a starting table places that table, grown by the
        // additional rows and columns.
        let template_style = self.table_edit_ui.table_insert.template.is_some().then(|| {
            table_style_choices(&self.tabs[i].scene.session.document)
                .into_iter()
                .find(|choice| choice.name.eq_ignore_ascii_case(&self.table_edit_ui.table_insert.style))
        });
        if let Some(Some(style)) = template_style {
            let count = |text: &str| {
                crate::entities::common::parse_typed_count(text)
                    .and_then(|n| usize::try_from(n).ok())
            };
            let (Some(extra_columns), Some(extra_rows)) = (
                count(&self.table_edit_ui.table_insert.extra_columns),
                count(&self.table_edit_ui.table_insert.extra_rows),
            ) else {
                self.table_edit_ui.table_insert.error =
                    crate::t!("Additional rows and columns must be whole numbers.").into_owned();
                return Task::none();
            };
            *crate::modules::annotate::table_cmd::template_options() =
                self.table_edit_ui.table_insert.template_options;
            let command = crate::modules::annotate::table_cmd::TableCommand::from_style(
                style,
                extra_rows,
                extra_columns,
            );
            self.active_modal = None;
            self.reset_modal_geometry();
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return Task::none();
        }
        // Counts are whole numbers (`=2*3`); the column width is a length.
        let parse_usize = |value: &str| {
            crate::entities::common::parse_typed_count(value)
                .and_then(|n| usize::try_from(n).ok())
                .filter(|value| *value > 0)
        };
        let parse_number = |value: &str| {
            crate::entities::common::parse_typed_length(value)
                .filter(|value| value.is_finite() && *value > 0.0)
        };
        let state = &self.table_edit_ui.table_insert;
        let window = state.insertion == TableInsertion::Window;
        let (Some(columns), Some(data_rows), Some(column_width), Some(row_lines)) = (
            parse_usize(&state.columns),
            parse_usize(&state.data_rows),
            parse_number(&state.column_width),
            parse_usize(&state.row_height),
        ) else {
            self.table_edit_ui.table_insert.error =
                crate::t!("Columns, rows, width, and height must be positive values.").into_owned();
            return Task::none();
        };
        {
            let mut saved = crate::modules::annotate::table_cmd::session();
            saved.columns = columns;
            saved.data_rows = data_rows;
            saved.column_width = column_width;
            saved.row_lines = row_lines;
            saved.window = window;
            saved.columns_fixed = state.columns_fixed;
            saved.rows_fixed = state.rows_fixed;
        }
        self.prefs.table_insert = *crate::modules::annotate::table_cmd::session();
        let doc = &self.tabs[i].scene.session.document;
        let style = table_style_choices(doc)
            .into_iter()
            .find(|choice| choice.name.eq_ignore_ascii_case(&state.style));
        let command = crate::modules::annotate::table_cmd::TableCommand::configured(
            style,
            (!window || state.columns_fixed).then_some(columns),
            (!window || state.rows_fixed).then_some(data_rows),
            column_width,
            row_lines,
            window,
            true,
            [
                &state.first_row_style,
                &state.second_row_style,
                &state.other_row_style,
            ],
        );
        self.active_modal = None;
        self.reset_modal_geometry();
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    pub(super) fn on_data_link_new(&mut self) -> Task<Message> {
        self.data_links.data_link_manager.name.clear();
        self.data_links.data_link_manager.path.clear();
        self.data_links.data_link_manager.path_type = LinkPathType::Full;
        self.data_links.data_link_manager.editing_handle = None;
        self.data_links.data_link_manager.editing = true;
        self.data_links.data_link_manager.range_kind = LinkRange::EntireSheet;
        self.data_links.data_link_manager.range.clear();
        self.data_links.data_link_manager.sheets.clear();
        self.data_links.data_link_manager.sheet.clear();
        self.data_links.data_link_manager.named_ranges.clear();
        self.data_links.data_link_manager.allow_write = false;
        self.data_links.data_link_manager.use_source_formatting = true;
        self.data_links.data_link_manager.update_source_formatting = true;
        self.data_links.data_link_manager.insert_table = false;
        self.data_links.data_link_manager.more_options = false;
        self.data_links.data_link_manager.status.clear();
        Task::none()
    }

    pub(super) fn on_data_link_select(&mut self, handle: Handle) -> Task<Message> {
        self.refresh_data_link_manager(Some(handle));
        Task::none()
    }

    pub(super) fn on_data_link_edit(&mut self) -> Task<Message> {
        let Some(choice) = self.data_links.data_link_manager.selected.clone() else {
            return Task::none();
        };
        let Some(link) = data_link(&self.tabs[self.active_tab].scene.session.document, choice.handle)
        else {
            return Task::none();
        };
        self.data_links.data_link_manager.editing = true;
        self.data_links.data_link_manager.editing_handle = Some(choice.handle);
        self.data_links.data_link_manager.name = choice.name.clone();
        let path = resolve_link_path(&self.tabs[self.active_tab].scene.session.document, link);
        self.data_links.data_link_manager.path = path.to_string_lossy().into_owned();
        self.data_links.data_link_manager.path_type = match link.path_option {
            2 => LinkPathType::Relative,
            3 => LinkPathType::FileName,
            _ => LinkPathType::Full,
        };
        let (sheet, range_kind, range) =
            link_selection(&self.tabs[self.active_tab].scene.session.document, link);
        let (sheets, named_ranges) = workbook_metadata(&path).unwrap_or_default();
        self.data_links.data_link_manager.sheets = sheets;
        self.data_links.data_link_manager.named_ranges = named_ranges;
        self.data_links.data_link_manager.sheet = sheet
            .filter(|value| {
                self.data_links.data_link_manager
                    .sheets
                    .iter()
                    .any(|candidate| candidate == value)
            })
            .or_else(|| self.data_links.data_link_manager.sheets.first().cloned())
            .unwrap_or_default();
        self.data_links.data_link_manager.range = range.unwrap_or_default();
        self.data_links.data_link_manager.range_kind = range_kind;
        self.data_links.data_link_manager.allow_write = link.update_option & UPDATE_ALLOW_SOURCE_UPDATE != 0;
        self.data_links.data_link_manager.use_source_formatting = link.update_option & UPDATE_SKIP_FORMAT == 0;
        self.data_links.data_link_manager.update_source_formatting =
            link.update_option & UPDATE_SKIP_FORMAT_AFTER_FIRST == 0;
        self.data_links.data_link_manager.status.clear();
        Task::none()
    }

    pub(super) fn on_data_link_field(&mut self, field: DataLinkField) -> Task<Message> {
        match field {
            DataLinkField::Name(value) => self.data_links.data_link_manager.name = value,
            DataLinkField::Path(value) => self.data_links.data_link_manager.path = value,
            DataLinkField::PathType(value) => self.data_links.data_link_manager.path_type = value,
            DataLinkField::RangeKind(value) => self.data_links.data_link_manager.range_kind = value,
            DataLinkField::Range(value) => self.data_links.data_link_manager.range = value,
            DataLinkField::Sheet(value) => self.data_links.data_link_manager.sheet = value,
            DataLinkField::AllowWrite(value) => self.data_links.data_link_manager.allow_write = value,
            DataLinkField::UseSourceFormatting(value) => {
                self.data_links.data_link_manager.use_source_formatting = value
            }
            DataLinkField::UpdateSourceFormatting(value) => {
                self.data_links.data_link_manager.update_source_formatting = value
            }
            DataLinkField::InsertTable(value) => self.data_links.data_link_manager.insert_table = value,
            DataLinkField::MoreOptions(value) => self.data_links.data_link_manager.more_options = value,
        }
        self.data_links.data_link_manager.status.clear();
        Task::none()
    }

    /// Web DATALINK: the picked .csv's bytes arrived. They are registered in
    /// the picked-source registry — so `DATALINKUPDATE` re-reads them
    /// in-session instead of failing on the absent filesystem — and fed to
    /// the same table-insert path the native typed-path command uses.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn on_datalink_csv_picked(
        &mut self,
        picked: Option<(String, Vec<u8>)>,
    ) -> Task<Message> {
        let Some((name, bytes)) = picked else {
            return Task::none();
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if !register_picked_source(&name, Arc::new(bytes)) {
            if let Some(name) = take_last_collision().take() {
                self.command_line.push_warning(
                    crate::tf!(
                        "\"{name}\" is already loaded with different contents; the existing file was kept."
                    )
                    .as_ref(),
                );
            }
            return Task::none();
        }
        self.place_data_link_table(&text, &name);
        Task::none()
    }

    pub(super) fn on_data_link_browse(&mut self) -> Task<Message> {
        Task::perform(
            async {
                let handle = crate::sys::file_dialog()
                    .set_title(crate::t!("Choose a Spreadsheet File").as_ref())
                    .add_filter(
                        crate::t!("Spreadsheet Files").as_ref(),
                        &["csv", "txt", "xls", "xlsx", "xlsb", "ods"],
                    )
                    .add_filter(crate::t!("All Files").as_ref(), &["*"])
                    .pick_file()
                    .await?;
                let path = crate::sys::handle_path(&handle);
                // The browser forgets the file the moment the pick resolves:
                // keep its bytes so preview, save, and later re-opens read
                // them instead of asking for the picker again.
                #[cfg(target_arch = "wasm32")]
                {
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
            |v0| Message::DataLink(DataLinkMsg::BrowseResult(v0)),
        )
    }

    pub(super) fn on_data_link_browse_result(&mut self, path: Option<PathBuf>) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        if let Some(name) = take_last_collision().take() {
            self.command_line.push_warning(
                crate::tf!(
                    "\"{name}\" is already loaded with different contents; the existing file was kept."
                )
                .as_ref(),
            );
        }
        if let Some(path) = path {
            self.data_links.data_link_manager.path = path.to_string_lossy().into_owned();
            let (sheets, named_ranges) = workbook_metadata(&path).unwrap_or_default();
            self.data_links.data_link_manager.sheets = sheets;
            self.data_links.data_link_manager.named_ranges = named_ranges;
            self.data_links.data_link_manager.sheet = self
                .data_links.data_link_manager
                .sheets
                .first()
                .cloned()
                .unwrap_or_default();
            if self.data_links.data_link_manager.range_kind == LinkRange::NamedRange {
                self.data_links.data_link_manager.range = self
                    .data_links.data_link_manager
                    .named_ranges
                    .first()
                    .cloned()
                    .unwrap_or_default();
            }
            self.data_links.data_link_manager.preview = read_tabular_file(
                &path,
                (!self.data_links.data_link_manager.sheet.is_empty())
                    .then_some(self.data_links.data_link_manager.sheet.as_str()),
                self.data_links.data_link_manager.range_kind,
                (!self.data_links.data_link_manager.range.is_empty())
                    .then_some(self.data_links.data_link_manager.range.as_str()),
            )
            .unwrap_or_default();
        }
        Task::none()
    }

    pub(super) fn on_data_link_save(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let name = self.data_links.data_link_manager.name.trim().to_string();
        let input_path = PathBuf::from(self.data_links.data_link_manager.path.trim());
        if name.is_empty() {
            self.data_links.data_link_manager.status = crate::t!("Enter a data link name.").into_owned();
            return Task::none();
        }
        if self.data_links.data_link_manager.links.iter().any(|link| {
            link.name.eq_ignore_ascii_case(&name)
                && Some(link.handle) != self.data_links.data_link_manager.editing_handle
        }) {
            self.data_links.data_link_manager.status =
                crate::t!("A data link with that name already exists.").into_owned();
            return Task::none();
        }
        let range = (self.data_links.data_link_manager.range_kind != LinkRange::EntireSheet)
            .then(|| self.data_links.data_link_manager.range.trim().to_string())
            .filter(|value| !value.is_empty());
        let preview = match read_tabular_file(
            &input_path,
            (!self.data_links.data_link_manager.sheet.is_empty())
                .then_some(self.data_links.data_link_manager.sheet.as_str()),
            self.data_links.data_link_manager.range_kind,
            range.as_deref(),
        ) {
            Ok(rows) => rows,
            Err(error) => {
                self.data_links.data_link_manager.status = error;
                return Task::none();
            }
        };
        let stored_path = match self.data_links.data_link_manager.path_type {
            // A full path as the user knows it, without the verbatim prefix
            // Windows canonical paths carry.
            LinkPathType::Full => std::fs::canonicalize(&input_path)
                .map(|path| {
                    crate::servers::allow_chosen(&path);
                    let text = path.to_string_lossy().into_owned();
                    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text).to_string())
                })
                .unwrap_or(input_path.clone()),
            LinkPathType::Relative => self.tabs[i]
                .scene
                .session.document
                .source_path
                .as_deref()
                .map(Path::new)
                .and_then(Path::parent)
                .and_then(|parent| input_path.strip_prefix(parent).ok())
                .map(Path::to_path_buf)
                .unwrap_or(input_path.clone()),
            LinkPathType::FileName => input_path
                .file_name()
                .map(PathBuf::from)
                .unwrap_or(input_path.clone()),
        };
        let path_option = match self.data_links.data_link_manager.path_type {
            LinkPathType::Full => 1,
            LinkPathType::Relative => 2,
            LinkPathType::FileName => 3,
        };
        let input_text = input_path.to_string_lossy().into_owned();
        let stored_text = stored_path.to_string_lossy().into_owned();
        let sheet = self.data_links.data_link_manager.sheet.clone();
        let settings = SpreadsheetLinkSettings {
            path: &input_text,
            stored_path: &stored_text,
            sheet: &sheet,
            kind: self.data_links.data_link_manager.range_kind,
            range: range.as_deref(),
            path_option,
            allow_write: self.data_links.data_link_manager.allow_write,
            use_source_formatting: self.data_links.data_link_manager.use_source_formatting,
            keep_source_formatting: self.data_links.data_link_manager.update_source_formatting,
        };
        self.push_undo_snapshot(i, "DATALINK");
        let document = &mut self.tabs[i].scene.session.document;
        let handle = if let Some(handle) = self.data_links.data_link_manager.editing_handle {
            if let Some(link) = data_link_mut(document, handle) {
                set_spreadsheet_link(link, &settings);
                stamp_data_link(link);
            }
            rename_data_link(document, handle, &name);
            handle
        } else {
            let mut link = DataLink::default();
            set_spreadsheet_link(&mut link, &settings);
            add_data_link(document, &name, link)
        };
        self.tabs[i].dirty = true;
        self.data_links.data_link_manager.editing = false;
        self.data_links.data_link_manager.editing_handle = None;
        self.data_links.data_link_manager.preview = preview.clone();
        self.refresh_data_link_manager(Some(handle));
        if self.data_links.data_link_manager.insert_table {
            let style = table_style_handle(
                &self.tabs[i].scene.session.document,
                &self.tabs[i].scene.session.document.header.current_table_style_name,
            );
            let table = build_table(&preview, style, None);
            let command =
                crate::modules::annotate::data_link::DataLinkPlaceCommand::existing(table, handle);
            self.active_modal = None;
            self.reset_modal_geometry();
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
        }
        Task::none()
    }

    pub(super) fn on_data_link_delete(&mut self) -> Task<Message> {
        let Some(handle) = self
            .data_links.data_link_manager
            .selected
            .as_ref()
            .map(|value| value.handle)
        else {
            return Task::none();
        };
        let i = self.active_tab;
        self.push_undo_snapshot(i, "DATALINK");
        for entity in self.tabs[i].scene.session.document.entities_mut() {
            if let EntityType::Table(table) = entity {
                for row in &mut table.rows {
                    for cell in &mut row.cells {
                        if cell.data_link_handle == Some(handle) {
                            cell.data_link_handle = None;
                            cell.has_linked_data = false;
                            cell.data_link_rows = 0;
                            cell.data_link_columns = 0;
                            cell.state.remove(
                                document::entities::table::CellStateFlags::LINKED
                                    | document::entities::table::CellStateFlags::CONTENT_LOCKED
                                    | document::entities::table::CellStateFlags::FORMAT_LOCKED,
                            );
                        }
                    }
                }
            }
        }
        remove_data_link(&mut self.tabs[i].scene.session.document, handle);
        self.tabs[i].dirty = true;
        self.data_links.data_link_manager.selected = None;
        self.refresh_data_link_manager(None);
        self.data_links.data_link_manager.status =
            crate::t!("Data link deleted; existing table values were retained.").into_owned();
        Task::none()
    }

    pub(super) fn on_data_link_insert(&mut self) -> Task<Message> {
        let Some(choice) = self.data_links.data_link_manager.selected.clone() else {
            return Task::none();
        };
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let Some(link) = data_link(doc, choice.handle) else {
            return Task::none();
        };
        let rows = match read_link_rows(doc, link) {
            Ok(rows) => rows,
            Err(error) => {
                self.data_links.data_link_manager.status = error;
                return Task::none();
            }
        };
        let style = table_style_handle(doc, &doc.header.current_table_style_name);
        let command = crate::modules::annotate::data_link::DataLinkPlaceCommand::existing(
            build_table(&rows, style, None),
            choice.handle,
        );
        self.active_modal = None;
        self.reset_modal_geometry();
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    /// Back from the Table Style dialog: the style lists and the current
    /// style as that dialog left them.
    pub(in crate::app) fn return_to_table_insert(&mut self) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        self.table_edit_ui.table_insert.styles = table_styles(doc);
        self.table_edit_ui.table_insert.style = doc.header.current_table_style_name.clone();
        self.refresh_table_insert_cell_styles();
        self.reset_annotation_modal(ModalKind::InsertTable);
    }

    pub(super) fn on_data_link_close(&mut self) -> Task<Message> {
        if std::mem::take(&mut self.data_links.data_link_cell_target) {
            self.active_modal = None;
            self.reset_modal_geometry();
            if let Some(link) = self.data_links.data_link_manager.selected.as_ref().map(|s| s.handle) {
                self.link_picked_cells(link);
            }
            return Task::none();
        }
        if self.data_links.data_link_parent_table {
            self.data_links.data_link_parent_table = false;
            let links = data_link_choices(&self.tabs[self.active_tab].scene.session.document);
            self.table_edit_ui.table_insert.links = links;
            self.table_edit_ui.table_insert.link = self.table_edit_ui.table_insert.links.first().cloned();
            self.reset_annotation_modal(ModalKind::InsertTable);
        } else {
            self.active_modal = None;
            self.reset_modal_geometry();
            self.ribbon.deactivate_tool();
        }
        Task::none()
    }

}

#[cfg(test)]
mod tests {
    /// A refused same-name re-pick must KEEP the old bytes: overwriting
    /// would silently retarget every reference reading that name.
    #[test]
    fn collision_refusal_keeps_the_registered_bytes() {
        register_picked_source("a.csv", Arc::new(b"old".to_vec()));
        let fresh = register_picked_source("a.csv", Arc::new(b"new".to_vec()));
        assert!(!fresh, "differing bytes under a live name are refused");
        assert_eq!(
            picked_source_bytes("a.csv").as_ref().map(|b| b.as_slice()),
            Some(&b"old"[..]),
            "the old registration survives the refusal"
        );
        // Identical bytes are a no-op accept.
        assert!(register_picked_source("a.csv", Arc::new(b"old".to_vec())));
    }

    use super::*;

    #[test]
    fn cell_ranges_are_normalized_and_missing_cells_are_blank() {
        let rows = vec![vec!["a".into(), "b".into(), "c".into()], vec!["d".into()]];
        assert_eq!(
            crop_range(rows, "C2:A1").unwrap(),
            vec![
                vec!["a".to_string(), "b".to_string(), "c".to_string()],
                vec!["d".to_string(), String::new(), String::new()],
            ]
        );
    }

    #[test]
    fn named_range_targets_accept_quoted_sheet_names() {
        assert_eq!(
            named_range_target("='Sheet One'!$A$1:$D$10"),
            Some(("Sheet One".into(), "A1:D10".into()))
        );
    }

    #[test]
    fn csv_links_apply_the_selected_cell_range() {
        let path = std::env::temp_dir().join(format!(
            "ocs-data-link-{}-{}.csv",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, "a,b,c\nd,e,f\n").unwrap();
        let rows = read_tabular_file(&path, None, LinkRange::CellRange, Some("B1:C2"));
        let _ = std::fs::remove_file(path);
        assert_eq!(
            rows.unwrap(),
            vec![
                vec!["b".to_string(), "c".to_string()],
                vec!["e".to_string(), "f".to_string()],
            ]
        );
    }

    #[test]
    fn a_cell_range_reads_its_own_cells_when_the_sheet_starts_below_a1() {
        // Nothing in row 1 or in column A: the sheet's cells start at B2.
        let cell = |text: &str| text.to_string();
        let sheet = vec![
            Vec::new(),
            vec![cell(""), cell("Mark"), cell("Qty")],
            vec![cell(""), cell("B1"), cell("4")],
            vec![cell(""), cell("C1"), cell("6")],
        ];
        let path = std::env::temp_dir().join(format!(
            "ocs-range-first-cell-{}-{}.xlsx",
            std::process::id(),
            line!()
        ));
        write_extraction_file(&path, &sheet).unwrap();
        let read = |cells: &str| {
            read_tabular_file(&path, Some("Sheet1"), LinkRange::CellRange, Some(cells))
        };
        let whole = read("B2:C4");
        let lower = read("C3:C4");
        // A range that starts above and left of the sheet's cells holds
        // the cells it reaches.
        let wider = read("A1:B3");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            whole,
            Ok(vec![
                vec![cell("Mark"), cell("Qty")],
                vec![cell("B1"), cell("4")],
                vec![cell("C1"), cell("6")],
            ])
        );
        assert_eq!(lower, Ok(vec![vec![cell("4")], vec![cell("6")]]));
        assert_eq!(wider, Ok(vec![vec![cell("Mark")], vec![cell("B1")]]));
    }

    /// `column_index` only checks `checked_mul(26)`, so a range like
    /// `A1:ZZZZZZ1` parses fine — and `(c0..=c1)` then collects one `String`
    /// per column: ~308 M slots (~7 GB) for 6 Z's, and a `capacity overflow`
    /// panic at 13 Z's. Columns past the widest row are empty in *every*
    /// row, so the window must be clamped to the data width.
    #[test]
    fn crop_range_bounds_oversized_column_spans() {
        let rows = vec![vec!["x".to_string()]];
        // 13 Z's: pre-fix, size_hint × size_of::<String>() exceeds isize::MAX
        // and Vec's capacity check panics before a single cell is read.
        assert_eq!(
            crop_range(rows.clone(), "A1:ZZZZZZZZZZZZZ1").unwrap(),
            vec![vec!["x".to_string()]]
        );
        // 6 Z's — the bug-hunt report's repro — stays bounded too.
        assert_eq!(
            crop_range(rows, "A1:ZZZZZZ1").unwrap(),
            vec![vec!["x".to_string()]]
        );
    }

    #[test]
    fn csv_links_read_from_registered_bytes() {
        let name = format!("ocs-registry-{}-{}.csv", std::process::id(), line!());
        register_picked_source(&name, Arc::new(b"a,b,c\nd,e,f\n".to_vec()));
        let rows = read_tabular_file(Path::new(&name), None, LinkRange::CellRange, Some("B1:C2"));
        assert_eq!(
            rows.unwrap(),
            vec![
                vec!["b".to_string(), "c".to_string()],
                vec!["e".to_string(), "f".to_string()],
            ]
        );
    }

    #[test]
    fn registered_bytes_match_by_file_name() {
        let key = format!("ocs-match-{}-{}.xlsx", std::process::id(), line!());
        register_picked_source(&format!(r"C:\drawings\{key}"), Arc::new(Vec::new()));
        // Exact key…
        assert!(picked_source_bytes(&format!(r"C:\drawings\{key}")).is_some());
        // …same file under a differently-cased bare name (the web stores only
        // the name, links may store the author's path)…
        assert!(picked_source_bytes(&key.to_ascii_uppercase()).is_some());
        // …and not another file.
        assert!(picked_source_bytes("ocs-match-other.xlsx").is_none());
    }

    #[test]
    fn registered_extraction_documents_match_by_file_name() {
        let key = format!("ocs-doc-{}-{}.dwg", std::process::id(), line!());
        register_extraction_document(&key, Document::new());
        assert!(extraction_document(&key.to_ascii_uppercase()).is_some());
        assert!(extraction_document("ocs-doc-other.dwg").is_none());
    }

    #[test]
    fn block_record_attributes_are_listed_and_read() {
        use document::entities::{AttributeDefinition, AttributeEntity, Insert, Line};
        use document::types::Vector3;

        let mut app = crate::app::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;

        let mut record = document::tables::BlockRecord::new("VALVE");
        record.handle = doc.allocate_handle();
        let owner = record.handle;
        doc.block_records.add(record).unwrap();

        let mut line = Line::new();
        line.start = Vector3::ZERO;
        line.end = Vector3::new(10.0, 0.0, 0.0);
        line.common.owner_handle = owner;
        let line_handle = doc.add_entity(EntityType::Line(line)).unwrap();

        let mut definition =
            AttributeDefinition::new("TAG1".into(), "Tag?".into(), "DEFAULT".into());
        definition.insertion_point = Vector3::new(15.0, 0.0, 0.0);
        definition.alignment_point = definition.insertion_point;
        definition.flags.constant = false;
        definition.common.owner_handle = owner;
        let definition_handle = doc
            .add_entity(EntityType::AttributeDefinition(Box::new(definition.clone())))
            .unwrap();
        // A constant tag that no instance sets: one placed instance still
        // resolves the default.
        let mut constant =
            AttributeDefinition::new("SIZE".into(), "Size?".into(), "2in".into());
        constant.insertion_point = Vector3::new(30.0, 0.0, 0.0);
        constant.alignment_point = constant.insertion_point;
        constant.flags.constant = true;
        constant.common.owner_handle = owner;
        let constant_handle = doc
            .add_entity(EntityType::AttributeDefinition(Box::new(constant.clone())))
            .unwrap();
        doc.block_records
            .get_mut("VALVE")
            .unwrap()
            .entity_handles = vec![line_handle, definition_handle, constant_handle];

        let mut insert = Insert::new("VALVE", Vector3::new(100.0, 50.0, 0.0));
        insert
            .attributes
            .push(AttributeEntity::from_definition(&definition, Some("A-101".into())));
        let insert_handle = doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();

        let mut records = Vec::new();
        collect_records(
            doc,
            None,
            None,
            &std::collections::BTreeSet::from(["VALVE".to_string()]),
            &mut records,
        );
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].name, "VALVE");
        let tag = records[0].values.get("Attribute.TAG1").unwrap().clone();
        let size = records[0].values.get("Attribute.SIZE").unwrap().clone();
        assert_eq!(tag, "A-101");
        assert_eq!(size, "2in", "constant definitions resolve to their default");

        // And the catalog exposes both tags as their own categories.
        let catalog = crate::app::extraction_catalog::properties(
            match doc.get_entity(insert_handle) {
                Some(EntityType::Insert(_)) => doc.get_entity(insert_handle).unwrap(),
                _ => panic!("the reference is there"),
            },
            doc,
        );
        assert!(
            catalog
                .iter()
                .any(|property| property.key == "Attribute.TAG1" && property.category == "Attributes"),
            "{catalog:?}"
        );
        assert!(
            catalog
                .iter()
                .any(|property| property.key == "Attribute.SIZE" && property.category == "Attributes"),
            "{catalog:?}"
        );
    }

    #[test]
    fn dynamic_block_parameters_are_listed_as_columns() {
        use super::*;
        use crate::scene::block_actions as actions;
        use crate::scene::block_distance_parameter as distance;
        use document::entities::{Insert, Line};
        use document::types::Vector3;
        use glam::DVec3;

        let mut app = crate::app::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let reference;
        {
            let doc = &mut app.tabs[i].scene.session.document;
            let mut record = document::tables::BlockRecord::new("FLAG");
            record.handle = doc.allocate_handle();
            let owner = record.handle;
            doc.block_records.add(record).unwrap();
            let mut line = Line::new();
            line.start = Vector3::ZERO;
            line.end = Vector3::new(10.0, 0.0, 0.0);
            line.common.owner_handle = owner;
            let line_handle = doc.add_entity(EntityType::Line(line)).unwrap();
            doc.block_records.get_mut("FLAG").unwrap().entity_handles = vec![line_handle];

            let insert = Insert::new("FLAG", Vector3::new(100.0, 50.0, 0.0));
            reference = doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        }
        let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));

        let def = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        // Build a distance parameter with a move action so the reference
        // really is dynamic.
        let source = &app.tabs[i].scene.session.document;
        let member = source.block_records.get("FLAG").unwrap().entity_handles[0];
        let parameter = distance::create(
            &mut app.tabs[i].scene.session.document,
            def,
            distance::Kind::Linear,
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
            Vector3::UNIT_Y,
        )
        .unwrap();
        let _ = actions::create(&mut app.tabs[i].scene.session.document, def, actions::Kind::Move, parameter, &[member], DVec3::ZERO).unwrap();
        let p = actions::all_parameters(&app.tabs[i].scene.session.document, def)
            .into_iter()
            .find(|p| p.handle == parameter)
            .unwrap();
        let name = p.name.clone();

        let _ = app.dispatch_command("BSAVE");
        let _ = app.dispatch_command("BCLOSE");

        let doc = &app.tabs[i].scene.session.document;
        let mut records = Vec::new();
        collect_records(
            doc,
            None,
            None,
            &std::collections::BTreeSet::from(["FLAG".to_string()]),
            &mut records,
        );
        assert_eq!(records.len(), 1);
        let dyn_value = records[0]
            .values
            .iter()
            .find(|(key, _)| key.starts_with("Parameter."))
            .map(|(_, value)| value.clone());
        assert_eq!(
            dyn_value,
            Some("10".to_string()),
            "the extraction reports the parameter value (name: {name})"
        );
        assert!(records[0].values.keys().any(|key| key.starts_with("Parameter.")));
        let _ = reference;
    }

    #[test]
    fn workbook_metadata_bytes_rejects_non_workbooks() {
        assert!(workbook_metadata_bytes(b"not a workbook").is_err());
    }
}
