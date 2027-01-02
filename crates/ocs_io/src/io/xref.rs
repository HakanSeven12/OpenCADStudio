// XREF resolution — scan a loaded document for external-reference blocks and
// populate them with geometry from the referenced DWG/DXF files.

use crate::io::held_files::{self, HeldFile};
use document::entities::{Block, BlockEnd};
use document::tables::TableEntry;
use document::types::{Handle, Vector3};
use document::{Document, EntityType};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
pub mod graph;
mod hierarchy;
mod rename;
pub use rename::rename_reference;
#[cfg(test)]
pub mod graph_tests;
mod source_read;
mod bind;
mod dependents;
mod listing;
mod paths;
mod symbols;
pub use bind::*;
pub use dependents::*;
pub use listing::*;
pub use paths::*;
use symbols::*;
pub use symbols::remap_hatch_links;

/// The merges kept for one reference block, newest last; none when it had none.
type KeptMerges = Option<Vec<HashMap<Handle, Handle>>>;

pub struct ReferenceMergeCheckpoint(Vec<(Handle, KeptMerges)>);
pub fn capture_reference_merges(handles: &HashSet<Handle>) -> ReferenceMergeCheckpoint {
    ReferenceMergeCheckpoint(
        merged_copies()
            .lock()
            .map(|m| handles.iter().map(|h| (*h, m.0.get(h).cloned())).collect())
            .unwrap_or_default(),
    )
}
pub fn restore_reference_merges(checkpoint: ReferenceMergeCheckpoint) {
    if let Ok(mut copies) = merged_copies().lock() {
        for (handle, previous) in checkpoint.0 {
            if let Some(previous) = previous {
                copies.0.insert(handle, previous);
            } else {
                copies.0.remove(&handle);
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod native_attachment_tests;

/// Names of the xrefs that resolved to nothing (`NotFound`) — the list the
/// one-line "unresolved references" warning after a web open shows.
pub fn unresolved_xref_names(infos: &[XrefInfo]) -> Vec<String> {
    infos
        .iter()
        .filter(|info| info.status == XrefStatus::NotFound)
        // The file name is what the user must drop on the page; the block
        // name may be a renamed `A$C$...` alias that matches no file.
        // Split on both separators: drawings carry Windows paths, which
        // `Path` does not split off Windows.
        .map(|info| {
            info.path
                .rsplit(['/', '\\'])
                .next()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map_or_else(|| info.name.clone(), str::to_string)
        })
        .collect()
}

// ── In-session xref byte registry (web) ────────────────────────────────
//
// The browser exposes no filesystem behind the path a drawing's XREF block
// carries, so the web build keeps the bytes of every DWG/DXF or IFC the user picked
// or dropped, keyed by file name — the xref counterpart of
// `image_model::register_source`. Resolution matches a block-record's
// `xref_path` against the registry by trailing file name (case-insensitive),
// the only component two machines can be expected to agree on. Native builds
// never consult the registry: `resolve_path` reads the real filesystem, so
// their behaviour is byte-identical to before. The registry itself compiles
// on every target so its pure matching logic stays unit-testable on the
// native host.

/// Lower-cased trailing component of a path-style xref reference. Drawings
/// store xref paths as the author wrote them (often an absolute foreign
/// path), so the file name is the only part a picked or dropped file on
/// another machine can be expected to match.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // unit-tested on native
pub fn file_name_key(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Do two xref references name the same file? Compares trailing components
/// case-insensitively (the web has no path beyond the name at all, and the
/// Windows paths most drawings were authored on are case-insensitive).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // unit-tested on native
pub fn same_file_name(a: &str, b: &str) -> bool {
    let (a, b) = (file_name_key(a), file_name_key(b));
    !a.is_empty() && a == b
}

/// Upper bound on registered drawings. Every open, drop, and XATTACH pick
/// registers its bytes; without a cap a day of opening large drawings grows
/// the wasm heap until the tab dies. Oldest registrations leave first —
/// enough for a parent drawing plus its usual handful of references.
const SOURCE_CAP: usize = 6;

/// The registered bytes by name, and the names in the order they came.
type SourceCache = (HashMap<String, Arc<Vec<u8>>>, VecDeque<String>);

fn source_cache() -> &'static Mutex<SourceCache> {
    static SOURCES: OnceLock<Mutex<SourceCache>> = OnceLock::new();
    SOURCES.get_or_init(|| Mutex::new((HashMap::default(), VecDeque::new())))
}

/// Source handle → host copy of every entity merged from a DWG xref, per
/// xref block. The copies get fresh handles on every merge, so a reload
/// re-links the dimension references that point at the old copies through
/// the source handle, which the source file keeps. A save writes those
/// references by that handle ([`store_references_by_source`]).
// ponytail: process-global and session-only. Open drawings whose xref blocks
// share a handle (two made from one template) each keep their own map, told
// apart by `matches_block`; closed ones keep theirs until `MERGES_KEPT` newer
// ones came. A reopened host starts empty and fills it as its xrefs are merged.
#[derive(Default)]
pub struct MergedCopies(HashMap<Handle, Vec<HashMap<Handle, Handle>>>);

/// The maps kept for one block record handle.
const MERGES_KEPT: usize = 32;

impl MergedCopies {
    pub fn insert(&mut self, br_handle: Handle, copies: HashMap<Handle, Handle>) {
        let kept = self.0.entry(br_handle).or_default();
        if kept.len() >= MERGES_KEPT {
            kept.remove(0);
        }
        kept.push(copies);
    }

    fn position(&self, doc: &Document, br_handle: Handle) -> Option<usize> {
        let kept = self.0.get(&br_handle)?;
        kept.iter().rposition(|copies| matches_block(doc, br_handle, copies))
    }

    /// The map of the copies `doc` holds in `br_handle` now.
    fn of(&self, doc: &Document, br_handle: Handle) -> Option<&HashMap<Handle, Handle>> {
        Some(&self.0.get(&br_handle)?[self.position(doc, br_handle)?])
    }

    /// Takes the map of the copies `doc` holds in `br_handle` out.
    pub fn take(&mut self, doc: &Document, br_handle: Handle) -> Option<HashMap<Handle, Handle>> {
        let at = self.position(doc, br_handle)?;
        Some(self.0.get_mut(&br_handle)?.remove(at))
    }
}

pub fn merged_copies() -> &'static Mutex<MergedCopies> {
    static MERGED: OnceLock<Mutex<MergedCopies>> = OnceLock::new();
    MERGED.get_or_init(Mutex::default)
}

/// The plot style each dependent layer has in its own drawing, by name, keyed
/// by the reference's block record and the layer's name in the host. The
/// Layer manager marks a dependent layer whose plot style in the host differs
/// as overridden.
// ponytail: session-wide like `merged_copies`; two open hosts with the same
// block record handle and dependent layer name share an entry.
fn xref_layer_plot_styles() -> &'static Mutex<HashMap<(Handle, String), String>> {
    static STYLES: OnceLock<Mutex<HashMap<(Handle, String), String>>> = OnceLock::new();
    STYLES.get_or_init(|| Mutex::new(HashMap::default()))
}

/// The plot style the dependent layer `layer` of the reference `block` has in
/// the referenced drawing, when it was loaded in this session.
pub fn xref_layer_plot_style(block: Handle, layer: &str) -> Option<String> {
    xref_layer_plot_styles()
        .lock()
        .ok()?
        .get(&(block, layer.to_uppercase()))
        .cloned()
}

/// FingerprintGUID of the drawing each xref block last loaded, keyed by the
/// host's own GUID and the block, so a reload can tell a revision (same
/// GUID) from another drawing that took the file's place.
// Observations are session-only; the first load also uses the stored
// AcDb:FileDepList expectation (native import populates that same list).
fn loaded_identities() -> &'static Mutex<HashMap<(String, Handle), String>> {
    static IDS: OnceLock<Mutex<HashMap<(String, Handle), String>>> = OnceLock::new();
    IDS.get_or_init(|| Mutex::new(HashMap::default()))
}

/// Some exporters repeat the same Acad:XRef row using different slashes.
/// Only resolve the ambiguity when *every* matching row has the same valid
/// fingerprint. Keep the document's dependency list intact for round trips.
fn expected_xref_guid(
    doc: &Document,
    record: &document::tables::BlockRecord,
) -> Result<Option<String>, String> {
    let error = match document::dwg_xref_fingerprint_guid(doc, record) {
        Ok(expected) => return Ok(expected),
        Err(error) => error.to_string(),
    };
    let path = record.xref_path.replace('\\', "/");
    let mut guids = doc
        .file_dependencies
        .iter()
        .filter(|row| {
            row.feature.eq_ignore_ascii_case("Acad:XRef")
                && row.file_name.replace('\\', "/").eq_ignore_ascii_case(&path)
        })
        .map(|row| {
            row.fingerprint_guid
                .as_deref()
                .and_then(document::ifccad::normalize_ifccad_fingerprint_guid)
        });
    let (Some(Some(first)), Some(Some(second))) = (guids.next(), guids.next()) else {
        return Err(error);
    };
    if first != second || guids.any(|guid| guid.as_ref() != Some(&first)) {
        return Err(error);
    }
    Ok(Some(first))
}

/// Point every dimension reference at an old xref copy to the copy of the
/// same source entity the reload just merged.
fn relink_reloaded_references(
    doc: &mut Document,
    br_handle: Handle,
    previous: HashMap<Handle, Handle>,
) {
    let current = match merged_copies().lock() {
        Ok(map) => map.of(doc, br_handle).cloned().unwrap_or_default(),
        Err(_) => return,
    };
    let moved: HashMap<Handle, Handle> = previous
        .iter()
        .filter_map(|(source, old)| Some((*old, *current.get(source)?)))
        .filter(|(old, new)| old != new)
        .collect();
    if moved.is_empty() {
        return;
    }
    use document::objects::{AssociativeData, ObjectType};
    let mut reactors: Vec<(Handle, Handle)> = Vec::new();
    for (handle, object) in doc.objects.iter_mut() {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(association) = &mut object.data else {
            continue;
        };
        for reference in association.references.iter_mut().flatten() {
            for slot in reference
                .xrefs
                .iter_mut()
                .chain(reference.intersection_objects.iter_mut())
            {
                if let Some(&new) = moved.get(slot) {
                    *slot = new;
                    reactors.push((new, *handle));
                }
            }
        }
    }
    for (entity, association) in reactors {
        if let Some(entity) = doc.get_entity_mut(entity) {
            if !entity.common().reactors.contains(&association) {
                entity.common_mut().reactors.push(association);
            }
        }
    }
}

/// Whether `copies` is the map of the copies `doc` holds in `br_handle` now:
/// every copy is still there, and it names exactly the block's own entities.
fn matches_block(doc: &Document, br_handle: Handle, copies: &HashMap<Handle, Handle>) -> bool {
    let mut direct = 0usize;
    for copy in copies.values() {
        let Some(entity) = doc.get_entity(*copy) else {
            return false;
        };
        if entity.common().owner_handle == br_handle {
            direct += 1;
        }
    }
    direct == doc.entities().filter(|e| e.common().owner_handle == br_handle).count()
}

/// The INSERTs that place the xref block `br_handle`.
fn xref_inserts(doc: &Document, br_handle: Handle) -> HashSet<Handle> {
    doc.entities()
        .filter_map(|entity| match entity {
            EntityType::Insert(insert)
                if doc
                    .block_records
                    .get(&insert.block_name)
                    .is_some_and(|br| br.handle == br_handle) =>
            {
                Some(insert.common.handle)
            }
            _ => None,
        })
        .collect()
}

/// The handle each copy of the xref `br_handle` has in the xref's own
/// drawing, by the copy's handle. `None` when the xref is not loaded.
pub fn source_handles(doc: &Document, br_handle: Handle) -> Option<HashMap<Handle, Handle>> {
    if let Some(keys) = ifc_slice::source_keys(doc, br_handle) {
        return Some(keys);
    }
    let map = merged_copies().lock().ok()?;
    let copies = map.of(doc, br_handle)?;
    Some(copies.iter().map(|(source, copy)| (*copy, *source)).collect())
}

/// Point the lines that follow a line of the xref `br_handle` at the copies
/// the drawing holds now (see [`crate::entities::follow_line`]).
fn link_following_lines(doc: &mut Document, br_handle: Handle) {
    if crate::entities::follow_line::followers(doc).is_empty() {
        return;
    }
    let copies: HashMap<Handle, Handle> = source_handles(doc, br_handle)
        .unwrap_or_default()
        .into_iter()
        .map(|(copy, source)| (source, copy))
        .collect();
    let inserts = xref_inserts(doc, br_handle);
    crate::entities::follow_line::relink(doc, |h| inserts.contains(&h), false, |source| copies.get(&source).copied());
}

/// Write the dimension references that end on a copy of an object of the
/// xref `br_handle` the way a file keeps them: the chain as far as the INSERT
/// that places the xref, and the handles the rest of it has in the xref's
/// own drawing (`xref_paths`). A file does not hold the copies, and their
/// handles last one session; [`link_stored_references`] is the way back.
fn store_references_by_source(doc: &mut Document, br_handle: Handle) {
    let Some(sources) = source_handles(doc, br_handle) else {
        return;
    };
    let inserts = xref_inserts(doc, br_handle);
    if inserts.is_empty() {
        return;
    }
    let store = |chain: &mut Vec<Handle>, paths: &mut Vec<String>| {
        let Some(at) = chain.iter().position(|handle| inserts.contains(handle)) else {
            return;
        };
        if at + 1 == chain.len() || !paths.is_empty() {
            return;
        }
        let stored: Option<Vec<String>> = chain[at + 1..]
            .iter()
            .map(|copy| {
                sources
                    .get(copy)
                    .map(|source| format!("{:X}", source.value()))
            })
            .collect();
        if let Some(stored) = stored {
            *paths = stored;
            chain.truncate(at + 1);
        }
    };
    use document::objects::{AssociativeData, ObjectType};
    for object in doc.objects.values_mut() {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(association) = &mut object.data else {
            continue;
        };
        for reference in association.references.iter_mut().flatten() {
            store(&mut reference.xrefs, &mut reference.xref_paths);
            store(
                &mut reference.intersection_objects,
                &mut reference.intersection_xref_paths,
            );
        }
    }
}

/// Point the dimension references a file kept by source handle (see
/// [`store_references_by_source`]) at the copies the merge of the xref
/// `br_handle` just made, and make the dimension's association a reactor of
/// them. A reference whose object the xref no longer has stays as it was read.
fn link_stored_references(doc: &mut Document, br_handle: Handle, copies: &HashMap<Handle, Handle>) {
    use document::objects::{AssociativeData, ObjectType};
    let stored = doc.objects.values().any(|object| match object {
        ObjectType::Associative(object) => match &object.data {
            AssociativeData::DimensionAssociation(association) => {
                association.references.iter().flatten().any(|reference| {
                    !reference.xref_paths.is_empty()
                        || !reference.intersection_xref_paths.is_empty()
                })
            }
            _ => false,
        },
        _ => false,
    });
    if !stored {
        return;
    }
    let inserts = xref_inserts(doc, br_handle);
    let link = |chain: &mut Vec<Handle>, paths: &mut Vec<String>| -> Vec<Handle> {
        if paths.is_empty() || !chain.last().is_some_and(|last| inserts.contains(last)) {
            return Vec::new();
        }
        let found: Option<Vec<Handle>> = paths
            .iter()
            .map(|path| {
                let source = u64::from_str_radix(path.trim(), 16).ok()?;
                copies.get(&Handle::new(source)).copied()
            })
            .collect();
        let Some(found) = found else {
            return Vec::new();
        };
        chain.extend(found.iter().copied());
        paths.clear();
        found
    };
    let mut reactors: Vec<(Handle, Handle)> = Vec::new();
    for (handle, object) in doc.objects.iter_mut() {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(association) = &mut object.data else {
            continue;
        };
        for reference in association.references.iter_mut().flatten() {
            let linked = link(&mut reference.xrefs, &mut reference.xref_paths)
                .into_iter()
                .chain(link(
                    &mut reference.intersection_objects,
                    &mut reference.intersection_xref_paths,
                ));
            reactors.extend(linked.map(|copy| (copy, *handle)));
        }
    }
    for (entity, association) in reactors {
        if let Some(entity) = doc.get_entity_mut(entity) {
            if !entity.common().reactors.contains(&association) {
                entity.common_mut().reactors.push(association);
            }
        }
    }
}

fn parsed_cache() -> &'static Mutex<HashMap<String, document::ReadOutcome>> {
    static PARSED: OnceLock<Mutex<HashMap<String, document::ReadOutcome>>> = OnceLock::new();
    PARSED.get_or_init(|| Mutex::new(HashMap::default()))
}

/// Keep a picked or dropped drawing's bytes, keyed by the file name the
/// drawing's xref references will be matched against. Registering supersedes
/// any eager parse cached for the same file, so a re-pick (or a drop that
/// finally supplies a missing reference) reloads from the new bytes.
///
/// Names are bare on the web, so two DISTINCT same-named drawings cannot be
/// told apart: the newest registration wins for resolution, ARCHIVE, and
/// XRELOAD alike — consistent with what the drawing itself displays, but a
/// fundamental browser limit (native distinguishes them by folder).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // mirrors image_model::register_source
pub fn register_source(name: &str, bytes: Arc<Vec<u8>>) {
    {
        let mut cache = source_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (map, order) = &mut *cache;
        // A differently-cased name is still the same browser source.
        // Keep only the newest spelling/bytes so lookup cannot return a
        // previous revision from a hash-map iteration in arbitrary order.
        map.retain(|key, _| key == name || !same_file_name(key, name));
        order.retain(|key| key == name || !same_file_name(key, name));
        if !map.contains_key(name) {
            order.push_back(name.to_string());
            while order.len() > SOURCE_CAP {
                if let Some(evicted) = order.pop_front() {
                    map.remove(&evicted);
                }
            }
        }
        map.insert(name.to_string(), bytes);
    }
    parsed_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retain(|parsed, _| !same_file_name(parsed, name));
}

/// Cache an off-thread parse (web parse worker) for the next resolve to
/// merge. The entry is one-shot: a resolve consumes it, so a later reload
/// re-reads the registered bytes instead of replaying a stale document.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn register_parsed(name: &str, outcome: document::ReadOutcome) {
    parsed_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(name.to_string(), outcome);
}

/// Registry key whose trailing file name matches `raw` (case-insensitive) —
/// the web stand-in for `resolve_path`, which has no filesystem to consult.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // unit-tested on native
pub fn find_registered_source(raw: &str) -> Option<String> {
    source_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .0
        .keys()
        .find(|key| same_file_name(key, raw))
        .cloned()
}

/// Bytes registered under exactly `key`.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn registered_bytes(key: &str) -> Option<Arc<Vec<u8>>> {
    source_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .0
        .get(key)
        .cloned()
}

/// Take the cached parse for `key`, if one is pending.
#[cfg(any(target_arch = "wasm32", test))]
fn take_parsed(key: &str) -> Option<document::ReadOutcome> {
    parsed_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(key)
}

/// Read a registered xref on the web: the cached off-thread parse when the
/// pick/open pre-pass produced one, otherwise a direct parse of the
/// registered bytes (the eager parse never caches recoverable outcomes —
/// those must keep their stats so phase 2 reports them as Failed, like the
/// native reader does).
#[cfg(target_arch = "wasm32")]
fn read_registered_outcome(
    key: &str,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> Result<document::ReadOutcome, String> {
    if let Some(mut outcome) = take_parsed(key) {
        finalize_xref_outcome(&mut outcome);
        return Ok(outcome);
    }
    let Some(bytes) = registered_bytes(key) else {
        return Err(format!("no registered bytes for xref \"{key}\""));
    };
    let mut outcome = read_outcome_from_bytes(key, bytes, progress)?;
    finalize_xref_outcome(&mut outcome);
    Ok(outcome)
}

/// Parse a registered drawing for transmittal dependency discovery without
/// consuming the one-shot parse cache used by XREF resolution.
#[cfg(target_arch = "wasm32")]
pub fn registered_document(key: &str) -> Result<Document, String> {
    let bytes =
        registered_bytes(key).ok_or_else(|| format!("no registered bytes for xref \"{key}\""))?;
    let mut outcome = read_outcome_from_bytes(key, bytes, None)?;
    finalize_xref_outcome(&mut outcome);
    Ok(outcome.document)
}

/// Apply the same post-parse fixups the file-open tail applies, so merged
/// xref content behaves like natively loaded content.
fn finalize_xref_outcome(outcome: &mut document::ReadOutcome) {
    let doc = &mut outcome.document;
    super::normalize_block_origins(doc);
    if outcome.stats.source_format == Some(document::SourceFormat::Dxf) {
        super::fix_dxf_layout_plot_settings(doc);
    }
    super::fix_viewport_status_flags(doc);
    crate::entities::mtext::settle_linked_columns(doc);
    super::take_back_civil_proxies(doc);
    super::fix_current_style_names(doc);
}

/// Parse DWG/DXF bytes into a reader outcome — `load_file_with_progress`
/// for the browser, where the "file" is the registry entry. Recoverable
/// parse issues stay in the stats instead of failing the read, matching the
/// native xref loader's behaviour (phase 2 turns them into Failed).
#[cfg(target_arch = "wasm32")]
fn read_outcome_from_bytes(
    name: &str,
    bytes: Arc<Vec<u8>>,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> Result<document::ReadOutcome, String> {
    use document::DwgReader;
    use document::DxfReader;
    // The readers keep their stream and want an owned, 'static buffer —
    // take the registry `Arc`'s contents by value (one copy; the worker
    // pre-parse makes this fallback path the exception, not the rule).
    let bytes = bytes.to_vec();
    let ext = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    // A `.bak`/`.sv$` copy hides the real format behind its extension —
    // sniff the leading bytes, exactly as the path-based reader does.
    let effective = if matches!(ext.as_str(), "bak" | "sv$") {
        super::sniff_dwg_or_dxf_bytes(&bytes).to_string()
    } else {
        ext.clone()
    };
    let file_len = bytes.len() as u64;
    let outcome = match effective.as_str() {
        "dwg" => {
            let options = ocs_save::dwg_read_options(false, file_len);
            let mut reader =
                DwgReader::from_stream_with_options(std::io::Cursor::new(bytes), options);
            if let Some(progress) = progress {
                reader.set_progress_callback(progress);
            }
            reader.read_with_stats()
        }
        "dxf" => DxfReader::from_reader(std::io::Cursor::new(bytes))
            .and_then(|reader| reader.read_with_stats()),
        _ => return Err(format!("Unsupported file format: .{ext}")),
    };
    let outcome = outcome.map_err(|error| ocs_save::dwg_read_error_message(&error, file_len))?;
    if !outcome.stats.has_usable_drawing_data() {
        return Err("initial read returned no source drawing records".to_string());
    }
    Ok(outcome)
}

/// Scan `doc` for XREF block-records, resolve their paths relative to
/// `base_dir`, and populate each xref block with entities from the
/// referenced file.
///
/// Returns a list of [`XrefInfo`] describing each xref block found.
pub fn resolve_xrefs(doc: &mut Document, base_dir: &Path) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, None, None, false, None)
}

/// Refresh a single DWG tree for an editing session. The source documents
/// stay read-only. Only the derived display geometry in the host is replaced.
pub fn refresh_nested_dwg(
    doc: &mut Document,
    base_dir: &Path,
    root: u64,
    hidden: &crate::io::xref_model::UnloadSet,
) -> Result<(), String> {
    use crate::io::xref_model::UnloadKey;
    let handle = Handle::new(root);
    let br = doc.block_records.iter().find(|r| r.handle == handle)
        .filter(|r| (r.flags.is_xref || r.flags.is_xref_overlay) && !r.flags.is_xref_unloaded)
        .ok_or("The parent reference is unavailable.")?;
    if !Path::new(&br.xref_path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dwg")) {
        return Err("The parent must be a DWG reference.".into());
    }
    let raw = br.xref_path.clone();
    let name = br.name.clone();
    let mut read = read_xref_file(&raw, base_dir, None);
    let Some(Ok(outcome)) = read.outcome.as_ref() else {
        return Err("Could not read the parent DWG.".into());
    };
    if outcome.stats.recovered() || !outcome.stats.stream_completed || outcome.stats.skipped_source_records > 0 {
        return Err("A complete parent DWG is required.".into());
    }
    read.session_hidden = hidden.as_set().iter().filter_map(|k| match k {
        UnloadKey::Nested(key) => Some(*key),
        UnloadKey::Direct(_) => None,
    }).collect();
    let mut results = Vec::new();
    merge_xref_reads(doc, vec![(name, raw, handle, read)], &mut results, None);
    if results.first().is_some_and(|r| r.status == XrefStatus::Loaded) {
        Ok(())
    } else {
        Err("Could not rebuild the nested reference.".into())
    }
}

/// The pictures and underlays that show in `doc` and whose file is nowhere to
/// be found, each once, under the path the drawing stores. Opening names them
/// like a missing reference.
#[cfg(not(target_arch = "wasm32"))]
pub fn missing_pictures(doc: &Document, base_dir: &Path) -> Vec<XrefInfo> {
    use document::objects::ObjectType;

    let shown = doc.entities().filter_map(|entity| match entity {
        EntityType::RasterImage(image) => image.definition_handle,
        EntityType::Underlay(underlay) => Some(underlay.definition_handle),
        _ => None,
    });
    let paths: std::collections::BTreeSet<&str> = shown
        .filter_map(|handle| match doc.objects.get(&handle)? {
            ObjectType::ImageDefinition(definition) => Some(definition.file_name.as_str()),
            ObjectType::UnderlayDefinition(definition) if !definition.unloaded => {
                Some(definition.file_path.as_str())
            }
            _ => None,
        })
        .filter(|path| !path.trim().is_empty())
        .collect();
    paths
        .into_iter()
        .filter(|path| crate::paths::resolve_image_file(path, Some(base_dir)).is_none())
        .map(|path| XrefInfo {
            name: path.rsplit(['/', '\\']).next().unwrap_or(path).to_string(),
            path: path.to_string(),
            status: XrefStatus::NotFound,
            diagnostics: Vec::new(),
            read_stats: None,
            source_sha256: None,
            ifc_receipt: None,
            missing_below: Vec::new(),
            other_drawing: false,
        })
        .collect()
}

/// Reload only the direct xref block records identified by `keys`.
///
/// Unlike [`resolve_xrefs`], this never touches unmatched references.  This is
/// the operation behind `XREF Reload <name>`: a targeted reload must not
/// silently reload (or alter the stale baseline of) every other reference.
pub fn resolve_xrefs_for_keys(
    doc: &mut Document,
    base_dir: &Path,
    keys: &HashSet<Handle>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, None, Some(keys), false, None)
}

pub fn resolve_xrefs_for_keys_in_session(
    doc: &mut Document,
    base_dir: &Path,
    keys: &HashSet<Handle>,
    session: Option<&ocs_save::IfccadSession>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, None, Some(keys), false, session)
}

/// Resolve XREFs while reporting completed work units. This is the open
/// path: a reference the file stores as unloaded stays unloaded.
///
/// Each reference contributes 1000 parse units and 1000 merge units. Parsing
/// progress comes directly from the DWG reader when available, so one large
/// XREF advances smoothly instead of making the file-open bar appear frozen.
pub fn resolve_xrefs_with_progress(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, progress, None, true, None)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_xrefs_with_preview(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<Arc<dyn Fn(usize, usize) + Send + Sync>>,
    session: Option<&ocs_save::IfccadSession>,
    batch: ifc_slice::ReadBatch,
) -> Vec<XrefInfo> {
    let scope = ResolveScope {
        only: None,
        honor_unloaded: true,
        session,
    };
    resolve_xrefs_with_ifc_batch(doc, base_dir, progress, scope, batch, None)
}

pub fn resolve_xrefs_with_progress_in_session(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<Arc<dyn Fn(usize, usize) + Send + Sync>>,
    session: Option<&ocs_save::IfccadSession>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, progress, None, true, session)
}

fn resolve_xrefs_with_filter(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
    only: Option<&HashSet<Handle>>,
    honor_unloaded: bool,
    session: Option<&ocs_save::IfccadSession>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_ifc_batch(
        doc,
        base_dir,
        progress,
        ResolveScope {
            only,
            honor_unloaded,
            session,
        },
        ifc_slice::ReadBatch::default(),
        None,
    )
}

/// Exercise the browser's registered-source reader and the same resolver
/// and merge on the native test host.
#[cfg(any(test, feature = "test-hooks"))]
pub fn resolve_xrefs_from_registered_ifc(doc: &mut Document) -> Vec<XrefInfo> {
    resolve_xrefs_with_ifc_batch(
        doc,
        Path::new(""),
        None,
        ResolveScope {
            only: None,
            honor_unloaded: false,
            session: None,
        },
        ifc_slice::ReadBatch::from_registry(),
        None,
    )
}

/// Direct and embedded block placements, including paper-space and table pictures.
#[cfg(not(target_arch = "wasm32"))]
fn visit_placed_blocks(doc: &Document, entity: &EntityType, mut visit: impl FnMut(Handle)) {
    use crate::entities::dim_override;

    match entity {
        EntityType::Insert(insert) => {
            if let Some(record) = doc.block_records.get(&insert.block_name) {
                visit(record.handle);
            }
        }
        EntityType::Dimension(dim) => {
            if let Some(record) = doc.block_records.get(&dim.base().block_name) {
                visit(record.handle);
            }
            for code in [
                dim_override::DIMBLK,
                dim_override::DIMBLK1,
                dim_override::DIMBLK2,
                dim_override::DIMLDRBLK,
            ] {
                if let Some(handle) = dim_override::handle(&entity.common().extended_data, code) {
                    visit(handle);
                }
            }
        }
        EntityType::Leader(leader) => {
            if let Some(handle) =
                dim_override::handle(&leader.common.extended_data, dim_override::DIMLDRBLK)
            {
                visit(handle);
            }
        }
        EntityType::Table(table) => {
            if let Some(handle) = table.block_record_handle {
                visit(handle);
            }
            for usage in crate::entities::block_ref::entity_owned_block_uses(doc, entity, 1.0) {
                visit(usage.block);
            }
        }
        EntityType::MultiLeader(leader) => {
            if let Some(handle) = leader.arrowhead_handle {
                visit(handle);
            }
            for line in leader
                .context
                .leader_roots
                .iter()
                .flat_map(|root| &root.lines)
            {
                if let Some(handle) = line.arrowhead_handle {
                    visit(handle);
                }
            }
            for usage in crate::entities::block_ref::entity_owned_block_uses(doc, entity, 1.0) {
                visit(usage.block);
            }
        }
        _ => {}
    }
}

/// Only an empty definition without an owner or any placement can be
/// redundant. Inspect references in every space before reading any DWGs.
#[cfg(not(target_arch = "wasm32"))]
fn unplaced_definition_candidates(doc: &Document) -> HashSet<Handle> {
    let roots: HashSet<_> = doc
        .block_records
        .iter()
        .filter(|r| (r.flags.is_xref || r.flags.is_xref_overlay) && !r.xref_path.is_empty())
        .map(|r| r.handle)
        .collect();
    if roots.len() < 2 {
        return HashSet::default();
    }
    let mut candidates: HashSet<_> = doc
        .block_records
        .iter()
        .filter(|r| {
            roots.contains(&r.handle)
                && !r.flags.is_xref_unloaded
                && r.insert_handles.is_empty()
                && r.entity_handles.is_empty()
                && Path::new(&r.xref_path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dwg"))
        })
        .map(|r| r.handle)
        .collect();
    if candidates.is_empty() {
        return HashSet::default();
    }
    for style in doc.dim_styles.iter() {
        for handle in [style.dimblk, style.dimblk1, style.dimblk2, style.dimldrblk] {
            candidates.remove(&handle);
        }
        for name in [&style.dimblk_name, &style.dimblk1_name, &style.dimblk2_name] {
            if let Some(record) = doc.block_records.get(name) {
                candidates.remove(&record.handle);
            }
        }
    }
    // Count placements in every block, including paperspace and unused local
    // definitions. Preserve any pre-existing body even with a stale member list.
    for entity in doc.entities() {
        visit_placed_blocks(doc, entity, |handle| {
            candidates.remove(&handle);
        });
        if !matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_)) {
            candidates.remove(&entity.common().owner_handle);
        }
    }
    let placed: HashSet<_> = roots.difference(&candidates).copied().collect();
    if placed.is_empty() || candidates.is_empty() {
        return HashSet::default();
    }
    candidates
}

/// The name, stored path and block of each reference to read. An unloaded one
/// goes into `result` as it is; one in `pending` is left for later.
fn entries_to_read(
    doc: &Document,
    only: Option<&HashSet<Handle>>,
    pending: &HashSet<Handle>,
    honor_unloaded: bool,
    result: &mut Vec<XrefInfo>,
) -> Vec<(String, String, Handle)> {
    // Auto-resolve every xref — frustum + LOD culling keep GPU cost bounded.
    let mut xref_entries: Vec<(String, String, Handle)> = Vec::new();
    for br in doc.block_records.iter() {
        if !(br.flags.is_xref || br.flags.is_xref_overlay)
            || br.xref_path.is_empty()
            || !only.is_none_or(|keys| keys.contains(&br.handle))
        {
            continue;
        }
        if pending.contains(&br.handle) {
            continue;
        }
        if honor_unloaded && br.flags.is_xref_unloaded {
            result.push(XrefInfo {
                name: br.name.clone(),
                path: br.xref_path.clone(),
                status: XrefStatus::Unloaded,
                diagnostics: Vec::new(),
                read_stats: None,
                source_sha256: None,
                #[cfg(not(target_arch = "wasm32"))]
                ifc_receipt: None,
                missing_below: Vec::new(),
                other_drawing: false,
            });
            continue;
        }
        xref_entries.push((br.name.clone(), br.xref_path.clone(), br.handle));
    }
    xref_entries
}

/// Read a reference from the bytes that the session holds for it.
fn read_session_source(
    session: Option<&ocs_save::IfccadSession>,
    br_handle: Handle,
    bytes: &ocs_save::ExternalSourceBytes,
    format: Option<document::ifccad::IfccadExternalSourceFormat>,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> XrefRead {
    let mut read = if bytes.resource_id == 1 {
        let mut read = read_source_bytes_for_format(
            &bytes.file_name,
            &bytes.bytes,
            format.unwrap_or(document::ifccad::IfccadExternalSourceFormat::Ifccad),
            None,
        );
        read.content = session
            .and_then(|s| s.external_source(br_handle))
            .map(|s| s.source);
        read.outcome = Some(Ok(document::ReadOutcome::new(
            Document::new(),
            document::ReadStats {
                record_stream_read: true,
                stream_completed: true,
                source_records: 1,
                decoded_source_records: 1,
                ..Default::default()
            },
        )));
        read
    } else {
        read_source_bytes_for_format(
            &bytes.file_name,
            &bytes.bytes,
            format.unwrap_or_else(|| source_read::inferred_format(&bytes.bytes)),
            progress,
        )
    };
    read.resource_id = Some(bytes.resource_id);
    read
}

/// The definitions of `pending` that no loaded reference brought in, which are
/// still to be read. The others go into `result` as deferred.
#[cfg(not(target_arch = "wasm32"))]
fn defer_nested_definitions(
    doc: &Document,
    base_dir: &Path,
    pending: &HashSet<Handle>,
    children: &HashMap<graph::XrefResourceId, Option<FileStamp>>,
    result: &mut Vec<XrefInfo>,
) -> HashSet<Handle> {
    let mut remaining = HashSet::default();
    for record in doc.block_records.iter().filter(|r| pending.contains(&r.handle)) {
        let matched = resolve_path(&record.xref_path, base_dir).and_then(|path| {
            let stamp = children.get(&graph::desktop_identity(&path))?;
            Some((path, *stamp))
        });
        if let Some((path, leaf_stamp)) = matched {
            // CAD files may repeat a nested drawing in the host table.
            // A successfully traversed leaf has no rows to re-key. Reuse
            // only that fact, never a partial or parent-specific tree.
            if let Some(stamp) = leaf_stamp {
                let key = NestedScanKey {
                    path: path.to_string_lossy().into_owned(),
                    root_key: record.handle.value(),
                    locator: record.xref_path.clone(),
                    host: doc.source_path.clone(),
                };
                remember_nested_scan(key, Some(stamp), NestedScan::default());
            }
            result.push(XrefInfo {
                name: record.name.clone(),
                path: path.to_string_lossy().into_owned(),
                status: XrefStatus::Deferred,
                diagnostics: Vec::new(),
                read_stats: None,
                source_sha256: None,
                ifc_receipt: None,
                missing_below: Vec::new(),
                other_drawing: false,
            });
        } else {
            remaining.insert(record.handle);
        }
    }
    remaining
}

/// Which references to read: all of them or `only` some, with or without those
/// that the user unloaded, and the drawing's native session.
struct ResolveScope<'a> {
    only: Option<&'a HashSet<Handle>>,
    honor_unloaded: bool,
    session: Option<&'a ocs_save::IfccadSession>,
}

fn resolve_xrefs_with_ifc_batch(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
    ResolveScope {
        only,
        honor_unloaded,
        session,
    }: ResolveScope,
    ifc_sources: ifc_slice::ReadBatch,
    upgrades: Option<&mut Vec<ifc_slice::continuity::runtime::PendingUpgrade>>,
) -> Vec<XrefInfo> {
    let mut result = Vec::new();
    // Resolve real placements first on open. Explicit reloads (including
    // inserting a deferred definition) must always read the requested files.
    #[cfg(not(target_arch = "wasm32"))]
    let pending = if only.is_none() && honor_unloaded && session.is_none() {
        unplaced_definition_candidates(doc)
    } else {
        HashSet::default()
    };
    #[cfg(target_arch = "wasm32")]
    let pending: HashSet<Handle> = HashSet::default();
    let ifc_views = ifc_slice::view_requests(doc);
    let xref_entries = entries_to_read(doc, only, &pending, honor_unloaded, &mut result);
    let xref_count = xref_entries.len();
    let total_units = xref_count.saturating_mul(2000);
    if let Some(progress) = &progress {
        progress(0, total_units);
    }

    // Phase 1 — parse every referenced file in parallel. Each `load_file`
    // reads and decodes an independent DWG/DXF and touches nothing in the host
    // `doc`, so the expensive parse of several large discipline files overlaps
    // instead of running back-to-back. (The merge in phase 2 mutates `doc`, so
    // it stays serial.) `resolve_path` is pure and `base_dir` is shared &-ref.
    use crate::par::prelude::*;
    let parse_units: std::sync::Arc<Vec<std::sync::atomic::AtomicU16>> = std::sync::Arc::new(
        (0..xref_count)
            .map(|_| std::sync::atomic::AtomicU16::new(0))
            .collect(),
    );
    let parsed: Vec<(String, String, Handle, XrefRead)> = xref_entries
        .into_par_iter()
        .enumerate()
        .map(|(xref_index, (block_name, raw_path, br_handle))| {
            let guard = (
                raw_path.clone(),
                doc.block_records
                    .iter()
                    .find(|r| r.handle == br_handle)
                    .is_some_and(|r| r.flags.is_xref_unloaded),
                session.map_or(0, |s| s.source_generation()),
            );
            let units = std::sync::Arc::clone(&parse_units);
            let nested_progress = progress.as_ref().map(|progress| {
                let progress = std::sync::Arc::clone(progress);
                let callback: std::sync::Arc<dyn Fn(u16) + Send + Sync> =
                    std::sync::Arc::new(move |value| {
                        units[xref_index]
                            .store(value.min(1000), std::sync::atomic::Ordering::Relaxed);
                        let completed = units
                            .iter()
                            .map(|unit| unit.load(std::sync::atomic::Ordering::Relaxed) as usize)
                            .sum();
                        progress(completed, total_units);
                    });
                callback
            });
            let format = session
                .and_then(|s| s.external_source(br_handle))
                .map(|source| source.source.format());
            let ifc_read = ifc_views.get(&br_handle).map(|view| match view {
                Ok(view) => match session.and_then(|s| s.external_source_bytes(br_handle, &raw_path)) {
                    Some(source) => ifc_sources.read_bound_for_host(&raw_path, base_dir, view, (doc, br_handle), upgrades.is_some(), &source),
                    None => ifc_sources.read_for_host(&raw_path, base_dir, view, doc, br_handle, upgrades.is_some()),
                },
                Err(error) => ifc_slice::failed_read(&raw_path, base_dir, error),
            });
            let mut read = if let Some(read) = ifc_read {
                read
            } else if let Some(bytes) =
                session.and_then(|s| s.external_source_bytes(br_handle, &raw_path))
            {
                read_session_source(session, br_handle, &bytes, format, nested_progress)
            } else if cfg!(target_arch = "wasm32")
                && session.and_then(|s| s.external_source(br_handle)).is_some()
            {
                XrefRead::default()
            } else {
                read_xref_file_for_format(&raw_path, base_dir, nested_progress, format)
            };
            parse_units[xref_index].store(1000, std::sync::atomic::Ordering::Relaxed);
            if let Some(progress) = &progress {
                let completed = parse_units
                    .iter()
                    .map(|unit| unit.load(std::sync::atomic::Ordering::Relaxed) as usize)
                    .sum();
                progress(completed, total_units);
            }
            read.guard = Some(guard);
            (block_name, raw_path, br_handle, read)
        })
        .collect();
    drop(ifc_sources);
    let updated_ifc: Vec<_> = parsed
        .iter()
        .filter(|(_, _, handle, read)| {
            ifc_views.contains_key(handle) && matches!(read.outcome.as_ref(), Some(Ok(_)))
        })
        .map(|(name, _, handle, _)| (name.clone(), *handle))
        .collect();
    for (_, handle) in &updated_ifc {
        if parsed
            .iter()
            .any(|(_, _, h, r)| h == handle && r.ifc_reload.is_none())
        {
            store_references_by_source(doc, *handle);
        }
    }
    let mut children = HashMap::default();
    merge_xref_reads_with_ifc_upgrades(
        doc,
        parsed,
        &mut result,
        progress.as_ref(),
        session,
        upgrades,
        (!pending.is_empty()).then_some(&mut children),
    );
    #[cfg(not(target_arch = "wasm32"))]
    if !pending.is_empty() {
        let remaining = defer_nested_definitions(doc, base_dir, &pending, &children, &mut result);
        if !remaining.is_empty() {
            result.extend(resolve_xrefs_with_filter(
                doc, base_dir, None, Some(&remaining), true, session,
            ));
        }
    }
    ifc_slice::warn_unresolved(doc, &updated_ifc, &mut result);
    result
}

pub mod ifc_slice;

/// What the read of one referenced drawing found, before the merge: the
/// file it resolved to, the reader's outcome (none when no file was found)
/// and the source hash of a damaged read.
#[derive(Clone, Debug, Default)]
pub struct XrefRead {
    root_stamp: Option<(u64, std::time::SystemTime)>,
    resolved: Option<PathBuf>,
    pub outcome: Option<Result<document::ReadOutcome, String>>,
    source_sha256: Option<String>,
    content: Option<document::ifccad::IfccadExternalSourceContent>,
    context: Option<document::IfccadRoundtripContext>,
    resource_id: Option<u64>,
    nested_rows: Vec<ocs_save::ExternalReferenceRow>,
    graph_diagnostics: Vec<String>,
    session_hidden: HashSet<u64>,
    guard: Option<(String, bool, u64)>,
    circular_root: bool,
    ifc_reload: Option<Box<ifc_slice::continuity::runtime::PendingReload>>,
}

impl XrefRead {
    pub fn insertion_units(&self) -> Option<i16> {
        Some(
            self.outcome
                .as_ref()?
                .as_ref()
                .ok()?
                .document
                .header
                .insertion_units,
        )
    }

    pub fn source_content(&self) -> Option<document::ifccad::IfccadExternalSourceContent> {
        let outcome = self.outcome.as_ref()?.as_ref().ok()?;
        if let Some(content) = &self.content {
            return Some(content.clone());
        }
        match outcome.stats.source_format {
            Some(document::SourceFormat::Dwg) => {
                Some(document::dwg_external_source_content(&outcome.document))
            }
            Some(document::SourceFormat::Dxf) => {
                Some(document::dxf_external_source_content(&outcome.document))
            }
            _ => None,
        }
    }
}

pub fn read_source_bytes(name: &str, bytes: &[u8]) -> XrefRead {
    read_source_bytes_for_format(name, bytes, source_read::inferred_format(bytes), None)
}

fn read_source_bytes_for_format(
    name: &str,
    bytes: &[u8],
    format: document::ifccad::IfccadExternalSourceFormat,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> XrefRead {
    let mut read = source_read::read(name, bytes, format, progress);
    if let Some(Ok(outcome)) = read.outcome.as_mut() {
        finalize_xref_outcome(outcome);
    }
    read
}

/// Read and parse the drawing that a reference stored as `raw_path` names,
/// resolved against `base_dir`. It touches no host document, so it can run
/// on any thread; [`merge_xref_reads`] merges the result.
pub fn read_xref_file(
    raw_path: &str,
    base_dir: &Path,
    progress: Option<std::sync::Arc<dyn Fn(u16) + Send + Sync>>,
) -> XrefRead {
    read_xref_file_for_format(raw_path, base_dir, progress, None)
}

fn read_xref_file_for_format(
    raw_path: &str,
    base_dir: &Path,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
    format: Option<document::ifccad::IfccadExternalSourceFormat>,
) -> XrefRead {
    // Native unknown schemes are retained, but must never reach filename fallback.
    if let Err(error) = document::external_source_location_from_cad_path(raw_path)
        .and_then(|location| document::external_source_location_to_cad_path(&location))
    {
        return XrefRead {
            outcome: Some(Err(format!(
                "Unsupported source location {raw_path}: {error}"
            ))),
            ..Default::default()
        };
    }
    let resolved = resolve_path(raw_path, base_dir);
    // Stamp the input before parsing. A replacement during the read must invalidate the walk.
    let root_stamp = resolved
        .as_deref()
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dwg"))
        })
        .and_then(|path| file_stamp(path.to_str()?));
    #[cfg(not(target_arch = "wasm32"))]
    let initial_fingerprint = resolved
        .as_ref()
        .and_then(|path| crate::io::edit_lock::FileFingerprint::capture(path).ok());
    let mut content = None;
    let mut context = None;
    #[cfg(not(target_arch = "wasm32"))]
    let outcome = resolved.as_ref().map(|path| {
        use document::ifccad::IfccadExternalSourceFormat;
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let ordinary_cad_path = match format {
            Some(IfccadExternalSourceFormat::Dwg) => matches!(ext.as_str(), "dwg" | "dwt" | "dws"),
            Some(IfccadExternalSourceFormat::Dxf) => ext == "dxf",
            Some(IfccadExternalSourceFormat::Ifccad) => false,
            Some(_) => false,
            None => matches!(ext.as_str(), "dwg" | "dwt" | "dws" | "dxf"),
        };
        if ordinary_cad_path {
            return super::load_file_with_progress(path, progress);
        }
        let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
        let read = source_read::read(
            &path.to_string_lossy(),
            &bytes,
            format.unwrap_or_else(|| source_read::inferred_format(&bytes)),
            progress,
        );
        content = read.content;
        context = read.context;
        read.outcome
            .unwrap_or_else(|| Err("Source read returned no outcome".into()))
            .and_then(|outcome| super::finalize_loaded_outcome(path, outcome))
    });
    // Web: read the registry — the cached off-thread parse when the
    // pick/open pre-pass made one, otherwise the registered bytes.
    #[cfg(target_arch = "wasm32")]
    let outcome = resolved.as_ref().map(|path| {
        let bytes = registered_bytes(&path.to_string_lossy());
        if format.is_none()
            && bytes.as_ref().is_some_and(|bytes| {
                source_read::inferred_format(bytes)
                    != document::ifccad::IfccadExternalSourceFormat::Ifccad
            })
        {
            return read_registered_outcome(&path.to_string_lossy(), progress);
        }
        let format = format.or_else(|| {
            bytes
                .as_ref()
                .map(|bytes| source_read::inferred_format(bytes))
        });
        match (format, bytes) {
            (Some(format), Some(bytes)) => {
                let read =
                    read_source_bytes_for_format(&path.to_string_lossy(), &bytes, format, progress);
                content = read.content;
                context = read.context;
                read.outcome
                    .unwrap_or_else(|| Err("Source read returned no outcome".into()))
            }
            _ => read_registered_outcome(&path.to_string_lossy(), progress),
        }
    });
    let source_sha256 = resolved.as_ref().and_then(|path| {
        let needs_fingerprint = match &outcome {
            Some(Ok(outcome)) => {
                outcome.stats.recovered()
                    || outcome.stats.skipped_source_records > 0
                    || !outcome.stats.stream_completed
            }
            Some(Err(_)) => true,
            None => false,
        };
        if !needs_fingerprint {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            super::stable_sha256_file(path, initial_fingerprint.as_ref())
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::io::recovery::sha256_file(path).ok()
        }
    });
    XrefRead {
        root_stamp,
        resolved,
        outcome,
        source_sha256,
        content,
        context,
        resource_id: None,
        nested_rows: Vec::new(),
        graph_diagnostics: Vec::new(),
        session_hidden: Default::default(),
        guard: None,
        circular_root: false,
        ifc_reload: None,
    }
}

/// Merge each read into its reference's block (`block_name`, the stored
/// `raw_path`, the block record `br_handle`), in the order given, so handle
/// allocation is deterministic. It reads no file.
pub fn merge_xref_reads(
    doc: &mut Document,
    parsed: Vec<(String, String, Handle, XrefRead)>,
    result: &mut Vec<XrefInfo>,
    progress: Option<&std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
) {
    merge_xref_reads_in_session(doc, parsed, result, progress, None)
}

pub fn merge_xref_reads_in_session(
    doc: &mut Document,
    parsed: Vec<(String, String, Handle, XrefRead)>,
    result: &mut Vec<XrefInfo>,
    progress: Option<&Arc<dyn Fn(usize, usize) + Send + Sync>>,
    session: Option<&ocs_save::IfccadSession>,
) {
    merge_xref_reads_with_ifc_upgrades(doc, parsed, result, progress, session, None, None)
}

/// A block's membership list can omit copies still in the flat entity store.
/// Check ownership once, before the first merge starts growing that store.
fn empty_xref_blocks(doc: &Document) -> HashSet<Handle> {
    let mut empty: HashSet<_> = doc
        .block_records
        .iter()
        .filter(|br| (br.flags.is_xref || br.flags.is_xref_overlay) && br.entity_handles.is_empty())
        .map(|br| br.handle)
        .collect();
    for entity in doc.entities() {
        if empty.is_empty() {
            break;
        }
        empty.remove(&entity.common().owner_handle);
    }
    empty
}

/// Merge a read that updates a tracked IFC view.
fn merge_ifc_reload(
    doc: &mut Document,
    (block_name, raw_path, br_handle): (String, String, Handle),
    read: &XrefRead,
    upgrades: Option<&mut Vec<ifc_slice::continuity::runtime::PendingUpgrade>>,
) -> XrefInfo {
    use ifc_slice::continuity::runtime::{self, Applied, ApplyMode};
    let mut diagnostics: Vec<String> = read
        .outcome
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .map(|o| {
            o.document
                .notifications
                .iter()
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let mode = if upgrades.is_some() {
        ApplyMode::Reload
    } else {
        ApplyMode::Materialize
    };
    let status = match runtime::apply(doc, &block_name, br_handle, read, mode) {
        Ok(Applied::Committed(s)) => {
            if mode == ApplyMode::Reload
                && read.ifc_reload.as_ref().is_some_and(|pending| {
                    pending.packet.view.completion == bim_drawing::output::Completion::Partial
                })
            {
                diagnostics.push("The IFC projection has warnings. Some lines may be missing.".into());
            }
            link_following_lines(doc, br_handle);
            diagnostics.push(format!(
                "IFC XREF: {} retained line bindings, {} fresh lines, {} unresolved dimension references.",
                s.retained_lines, s.fresh_lines, s.unresolved_references
            ));
            XrefStatus::Loaded
        }
        Ok(Applied::Preview(p)) => {
            diagnostics.push(format!("IFC v3 upgrade requires review: {} dimension references will remain unresolved. Keep v2 or accept the upgrade.",p.summary.unresolved_references));
            if let Some(queue) = upgrades {
                queue.push(p);
            }
            XrefStatus::Failed
        }
        Err(error) => {
            diagnostics.push(error);
            XrefStatus::Failed
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    let ifc_receipt = read.ifc_reload.as_deref()
        .filter(|_| status == XrefStatus::Loaded)
        .and_then(|pending| ifc_slice::continuity::reuse::receipt(doc, br_handle, pending));
    XrefInfo {
        name: block_name,
        path: read
            .resolved
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(raw_path),
        status,
        diagnostics,
        read_stats: read
            .outcome
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map(|o| o.stats.clone()),
        source_sha256: read.source_sha256.clone(),
        #[cfg(not(target_arch = "wasm32"))]
        ifc_receipt,
        missing_below: Vec::new(),
        other_drawing: false,
    }
}

/// Whether the file that a reference loads now is another drawing than the one
/// it loaded before.
fn is_other_drawing(
    doc: &Document,
    br_handle: Handle,
    session: Option<&ocs_save::IfccadSession>,
    loaded_guid: &str,
    expected: Option<String>,
) -> bool {
    let observed =
        session.and_then(|session| session.observe_external_source_guid(br_handle, loaded_guid));
    if let Some(changed) = observed {
        return changed;
    }
    let Some(loaded) = document::ifccad::normalize_ifccad_fingerprint_guid(loaded_guid) else {
        return false;
    };
    let has_host_identity = !doc.header.fingerprint_guid.is_empty() || doc.source_path.is_some();
    let previous = if has_host_identity {
        let host_key = format!(
            "{}|{}",
            doc.header.fingerprint_guid,
            doc.source_path.as_deref().unwrap_or_default()
        );
        loaded_identities()
            .lock()
            .ok()
            .and_then(|mut ids| ids.insert((host_key, br_handle), loaded.clone()))
            .or(expected)
    } else {
        expected
    };
    previous.is_some_and(|previous| !previous.eq_ignore_ascii_case(&loaded))
}

/// Put the content of a newly read `source` in the place of what the reference
/// holds. `known_empty`: the reference's block holds nothing.
///
/// Reload is replacement, never append. Keep the prior merge
/// intact until parsing succeeded, then discard its generated
/// entities, sortents, and dependent symbols immediately before
/// importing the replacement content.
///
/// VISRETAIN=1 (`header.retain_xref_visibility`): host-side
/// layer overrides survive the purge — snapshot them first and
/// re-apply onto the freshly merged layers below. Without this
/// every reload silently reset frozen/off/color tweaks the
/// user made on `name|*` layers back to file defaults.
fn replace_reference_content(
    doc: &mut Document,
    (block_name, raw_path, br_handle): (&str, &str, Handle),
    source: Document,
    known_empty: bool,
) {
    let visretain = doc.header.retain_xref_visibility;
    let kept_layers = if visretain {
        snapshot_dependent_layers(doc, block_name)
    } else {
        HashMap::default()
    };
    let kept_handles = DependentHandles::of(doc, block_name);
    let is_ifc = ifc_slice::is_ifc(Path::new(raw_path));
    let previous = if is_ifc { None } else {
        merged_copies().lock().ok()
            .and_then(|mut map| map.take(doc, br_handle))
    };
    // A second read of this handle must unload the first one's copies.
    let _ = unload_reference_inner(doc, br_handle.value(), known_empty);
    remove_pipe_symbols(doc, block_name);
    ensure_block_entities(doc, block_name);
    if is_ifc {
        merge_xref_display_block(doc, block_name, br_handle, source);
        let copies = ifc_slice::source_keys(doc, br_handle).unwrap_or_default()
            .into_iter().map(|(copy,source)|(source,copy)).collect();
        link_stored_references(doc, br_handle, &copies);
    } else {
        merge_xref_into_block(doc, block_name, br_handle, source);
    }
    kept_handles.put_back(doc);
    link_following_lines(doc, br_handle);
    // Frozen IFC relinking is host-local; never read/write another
    // drawing's numeric-keyed DWG copy map.
    if let Some(previous) = previous.filter(|_| !is_ifc) {
        relink_reloaded_references(doc, br_handle, previous);
    }
    // The merged body landed above the pre-merge ENDBLK; any
    // definition whose terminator now trails its body is
    // re-terminated.
    crate::entities::block_ref::normalize_block_terminators(doc);
    if visretain {
        restore_dependent_layers(doc, block_name, kept_layers);
    }
}

/// Note the drawings that the loaded reference brought in, each with its stamp
/// when it has no references of its own.
#[cfg(not(target_arch = "wasm32"))]
fn remember_loaded_children(
    children: &mut HashMap<graph::XrefResourceId, Option<FileStamp>>,
    nested_rows: &[ocs_save::ExternalReferenceRow],
) {
    let parents: HashSet<_> = nested_rows.iter().map(|r| r.parent_key).collect();
    for row in nested_rows {
        if row.status != "Loaded" {
            continue;
        }
        if let Some(path) = row.found_at.as_deref().map(Path::new) {
            if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dwg")) {
                let stamp = if parents.contains(&row.key) {
                    None
                } else {
                    path.to_str().and_then(file_stamp)
                };
                children
                    .entry(graph::desktop_identity(path))
                    .and_modify(|previous| {
                        if *previous != stamp {
                            *previous = None;
                        }
                    })
                    .or_insert(stamp);
            }
        }
    }
}

/// Whether a read is damaged, and the messages of its reader.
fn read_problems(outcome: &document::ReadOutcome) -> (bool, Vec<String>) {
    let recovered = outcome.stats.recovered()
        || outcome.stats.skipped_source_records > 0
        || !outcome.stats.stream_completed
        || outcome.document.notifications.iter().any(|item| {
            item.notification_type == document::notification::NotificationType::Error
        });
    let mut diagnostics: Vec<String> = outcome
        .document
        .notifications
        .iter()
        .map(ToString::to_string)
        .collect();
    diagnostics.extend(
        outcome
            .stats
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.clone()),
    );
    (recovered, diagnostics)
}

/// Whether the reference changed after its read began.
fn is_obsolete(
    doc: &Document,
    br_handle: Handle,
    read: &XrefRead,
    session: Option<&ocs_save::IfccadSession>,
) -> bool {
    read.guard
        .as_ref()
        .is_some_and(|(path, unloaded, generation)| {
            session.map_or(0, |s| s.source_generation()) != *generation
                || !doc.block_records.iter().any(|r| {
                    r.handle == br_handle
                        && r.xref_path == *path
                        && r.flags.is_xref_unloaded == *unloaded
                })
        })
}

/// The report of a read that is no longer wanted.
fn obsolete_read(block_name: String, raw_path: String) -> XrefInfo {
    XrefInfo {
        name: block_name,
        path: raw_path,
        status: XrefStatus::Failed,
        diagnostics: vec!["Reference changed while loading; obsolete source result ignored".into()],
        read_stats: None,
        source_sha256: None,
        #[cfg(not(target_arch = "wasm32"))]
        ifc_receipt: None,
        missing_below: Vec::new(),
        other_drawing: false,
    }
}

/// The fingerprint that the drawing expects of a reference's file. An error when
/// the session refuses what was read.
fn expected_guid(
    doc: &Document,
    br_handle: Handle,
    session: Option<&ocs_save::IfccadSession>,
    source_content: Option<&document::ifccad::IfccadExternalSourceContent>,
) -> Result<Option<String>, String> {
    let expected = match doc.block_records.iter().find(|r| r.handle == br_handle) {
        Some(record) => expected_xref_guid(doc, record)?,
        None => None,
    };
    if let Some(session) = session {
        if session.external_source(br_handle).is_some() {
            let content = source_content.ok_or("Source format metadata is unavailable")?;
            session.check_external_source_reload(br_handle, content)?;
        }
    }
    Ok(expected)
}

fn merge_xref_reads_with_ifc_upgrades(
    doc: &mut Document,
    parsed: Vec<(String, String, Handle, XrefRead)>,
    result: &mut Vec<XrefInfo>,
    progress: Option<&Arc<dyn Fn(usize, usize) + Send + Sync>>,
    session: Option<&ocs_save::IfccadSession>,
    mut upgrades: Option<&mut Vec<ifc_slice::continuity::runtime::PendingUpgrade>>,
    mut loaded_children: Option<&mut HashMap<graph::XrefResourceId, Option<FileStamp>>>,
) {
    let xref_count = parsed.len();
    let total_units = xref_count.saturating_mul(2000);
    let report = |merge_index: usize| {
        if let Some(progress) = progress {
            progress(
                xref_count
                    .saturating_mul(1000)
                    .saturating_add((merge_index + 1).saturating_mul(1000)),
                total_units,
            );
        }
    };
    result.reserve(parsed.len());
    // Ordinary merges populate only the target and freshly allocated nested
    // blocks. An IFC continuity update can replace the host, so don't carry
    // any knowledge of empty blocks across such an update.
    let mut empty = if xref_count > 1 && parsed.iter().all(|(_, _, _, r)| r.ifc_reload.is_none()) {
        empty_xref_blocks(doc)
    } else {
        HashSet::default()
    };
    for (merge_index, (block_name, raw_path, br_handle, mut read)) in parsed.into_iter().enumerate()
    {
        if is_obsolete(doc, br_handle, &read, session) {
            result.push(obsolete_read(block_name, raw_path));
            continue;
        }
        if read.ifc_reload.is_some() {
            result.push(merge_ifc_reload(
                doc,
                (block_name, raw_path, br_handle),
                &read,
                upgrades.as_deref_mut(),
            ));
            report(merge_index);
            continue;
        }
        if let Err(error) = graph::prepare_read(doc, br_handle, &raw_path, &mut read, session) {
            read.outcome = Some(Err(error));
        }
        let source_content = read.source_content();
        // Only a complete ordinary DWG walk can stand in for the palette's own scan.
        // Never publish session-specific choices or a tree with hidden descendants.
        let cache_walk = session.is_none()
            && read.session_hidden.is_empty()
            && read.resource_id.is_none()
            && read
                .guard
                .as_ref()
                .is_some_and(|(_, unloaded, _)| !*unloaded)
            && read.root_stamp.is_some();
        let root_stamp = read.root_stamp;
        let first_diagnostic = read.graph_diagnostics.first().cloned();
        let XrefRead {
            resolved,
            outcome: xref_outcome,
            source_sha256,
            nested_rows,
            graph_diagnostics,
            circular_root,
            ..
        } = read;
        let xref_outcome = xref_outcome.map(|outcome| {
            let outcome = outcome?;
            // The root of a circle is this drawing, not a source to compare.
            let session = session.filter(|_| !circular_root);
            let expected = expected_guid(doc, br_handle, session, source_content.as_ref())?;
            Ok::<_, String>((outcome, expected))
        });
        let mut other_drawing = false;
        let missing_below: Vec<String> = nested_rows
            .iter()
            .filter(|row| row.status == "NotFound")
            .map(|row| row.name.clone())
            .collect();
        let (status, diagnostics, read_stats) = match xref_outcome {
            Some(Ok((outcome, expected))) => {
                let (recovered, mut diagnostics) = read_problems(&outcome);
                diagnostics.extend(graph_diagnostics);
                if recovered {
                    (XrefStatus::Failed, diagnostics, Some(outcome.stats))
                } else {
                    let loaded_guid = match source_content.as_ref() {
                        Some(content) => content.fingerprint_guid().unwrap_or(""),
                        None => &outcome.document.header.fingerprint_guid,
                    };
                    other_drawing = is_other_drawing(doc, br_handle, session, loaded_guid, expected);
                    let known_empty = empty.remove(&br_handle);
                    replace_reference_content(
                        doc,
                        (&block_name, &raw_path, br_handle),
                        outcome.document,
                        known_empty,
                    );
                    // Only a successful merge counts. Missing, circular and
                    // deliberately unloaded edges must not suppress a host DWG.
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(children) = loaded_children.as_deref_mut() {
                        remember_loaded_children(children, &nested_rows);
                    }
                    if let Some(session) = session {
                        session.set_nested_source_rows(br_handle, nested_rows);
                    } else if cache_walk {
                        if let Some(path) = resolved.as_deref().and_then(Path::to_str) {
                            let key = NestedScanKey {
                                path: path.to_owned(),
                                root_key: br_handle.value(),
                                locator: raw_path.clone(),
                                host: doc.source_path.clone(),
                            };
                            let scan = NestedScan {
                                stamps: Vec::new(),
                                missing: Vec::new(),
                                circular_root,
                                diagnostic: first_diagnostic,
                                rows: nested_rows,
                            };
                            remember_nested_scan(key, root_stamp, scan);
                        }
                    }
                    (XrefStatus::Loaded, diagnostics, Some(outcome.stats))
                }
            }
            Some(Err(error)) => (XrefStatus::Failed, vec![error], None),
            None => (XrefStatus::NotFound, Vec::new(), None),
        };

        result.push(XrefInfo {
            name: block_name,
            path: resolved
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(raw_path),
            status,
            diagnostics,
            read_stats,
            source_sha256,
            #[cfg(not(target_arch = "wasm32"))]
            ifc_receipt: None,
            missing_below,
            other_drawing,
        });
        report(merge_index);
    }
}

/// Underlay files named by a relative (or moved) path: read them from where
/// the drawing is and register the bytes under the stored path, which is
/// what the underlay's definition names.
#[cfg(not(target_arch = "wasm32"))]
pub fn register_underlay_sources(doc: &Document, base_dir: &Path) {
    for object in doc.objects.values() {
        let document::objects::ObjectType::UnderlayDefinition(def) = object else {
            continue;
        };
        let stored = def.file_path.as_str();
        if stored.is_empty()
            || Path::new(stored).is_absolute()
                && crate::servers::allowed(stored)
                && Path::new(stored).exists()
        {
            continue;
        }
        if let Some(bytes) = resolve_path(stored, base_dir).and_then(|p| std::fs::read(p).ok()) {
            crate::media::pdf_source::register_source(stored, std::sync::Arc::new(bytes));
        }
    }
    // Point cloud scans are large and read lazily: register where they are.
    let drawing = crate::entities::point_cloud::OfDrawing::of(doc);
    for object in doc.objects.values() {
        let document::objects::ObjectType::ClassObject(object) = object else {
            continue;
        };
        let (document::objects::ClassObjectData::PointCloudDefinitionEx(def)
        | document::objects::ClassObjectData::PointCloudDefinition(def)) = &object.data
        else {
            continue;
        };
        let stored = def.source_filename.trim();
        if let Some(found) = (!stored.is_empty())
            .then(|| resolve_path(stored, base_dir))
            .flatten()
        {
            crate::entities::point_cloud::register_source(&drawing, stored, found);
        }
    }
}

/// Layer properties an override can change, as compared for the
/// "Layer property overrides" row.
#[derive(Clone, PartialEq)]
struct LayerLook {
    color: document::types::Color,
    line_type: String,
    line_weight: document::types::LineWeight,
    off: bool,
    frozen: bool,
    locked: bool,
    plottable: bool,
}

impl LayerLook {
    fn of(layer: &document::tables::Layer) -> Self {
        Self {
            color: layer.color,
            line_type: layer.line_type.to_uppercase(),
            line_weight: layer.line_weight,
            off: layer.flags.off,
            frozen: layer.flags.frozen,
            locked: layer.flags.locked,
            plottable: layer.is_plottable,
        }
    }
}

/// The source file's layers by upper-case name, read once per file version.
fn source_layers(path: &Path) -> Option<HashMap<String, LayerLook>> {
    type Cache =
        std::sync::Mutex<HashMap<PathBuf, (std::time::SystemTime, HashMap<String, LayerLook>)>>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let cache = CACHE.get_or_init(Default::default);
    if let Some((stamp, layers)) = cache.lock().ok()?.get(path) {
        if *stamp == modified {
            return Some(layers.clone());
        }
    }
    let doc = super::load_file(path).ok()?;
    let layers: HashMap<String, LayerLook> = doc
        .layers
        .iter()
        .map(|layer| (layer.name.to_uppercase(), LayerLook::of(layer)))
        .collect();
    cache
        .lock()
        .ok()?
        .insert(path.to_path_buf(), (modified, layers.clone()));
    Some(layers)
}

/// Whether any of reference `name`'s layers was changed in the host — the
/// Properties "Layer property overrides" row. Compares the host's dependent
/// layers with the source file's own.
pub fn layer_overrides(doc: &Document, name: &str, raw_path: &str, base_dir: &Path) -> bool {
    let Some(source) = resolve_path(raw_path, base_dir).and_then(|p| source_layers(&p)) else {
        return false;
    };
    let prefix = format!("{}|", name.to_uppercase());
    doc.layers.iter().any(|layer| {
        let upper = layer.name.to_uppercase();
        let Some(own) = upper.strip_prefix(&prefix) else {
            return false;
        };
        let Some(original) = source.get(own) else {
            return false;
        };
        let mut here = LayerLook::of(layer);
        // Dependent linetypes carry the reference prefix.
        if let Some(stripped) = here.line_type.strip_prefix(&prefix) {
            here.line_type = stripped.to_string();
        }
        here != *original
    })
}

/// Web: there is no filesystem behind a stored path, so a reference resolves
/// to the name-keyed bytes registry instead (trailing-name match); the
/// returned path is the registry key.
#[cfg(target_arch = "wasm32")]
pub fn resolve_path(raw: &str, _base_dir: &Path) -> Option<PathBuf> {
    find_registered_source(raw).map(PathBuf::from)
}

/// Try to build an absolute path from a raw xref path string.
/// Handles absolute paths, relative paths, and Windows-style separators.
#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_path(raw: &str, base_dir: &Path) -> Option<PathBuf> {
    let dirs = std::env::var_os("OCS_XREF_PATH")
        .map(|v| std::env::split_paths(&v).collect::<Vec<_>>())
        .unwrap_or_default();
    resolve_path_in(raw, base_dir, &dirs)
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_path_in(raw: &str, base_dir: &Path, search_dirs: &[PathBuf]) -> Option<PathBuf> {
    let p = PathBuf::from(raw.replace('\\', "/"));
    // A path on a server that the user has not allowed is not opened: only
    // its file name is looked for.
    if crate::servers::allowed(raw) {
        let direct = if p.is_absolute() {
            p.clone()
        } else {
            base_dir.join(&p)
        };
        if direct.is_file() {
            return Some(direct);
        }
        if let Some(found) = host_path_variants(&direct)
            .into_iter()
            .find_map(|c| crate::paths::find_ignoring_case(&c))
        {
            return Some(found);
        }
    }
    let name = p.file_name()?;
    std::iter::once(base_dir.to_path_buf())
        .chain(std::iter::once(base_dir.join("xref")))
        .chain(search_dirs.iter().cloned())
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .or_else(|| {
            // Last, where the file lies if it moved together with the drawing.
            if !crate::servers::allowed(raw) {
                return None;
            }
            crate::paths::moved_with_drawing(raw, base_dir)
                .into_iter()
                .find_map(|candidate| crate::paths::find_ignoring_case(&candidate))
        })
}

/// `path` with its `..` steps taken (never above the root), and the same
/// host file seen from the other side of a Flatpak sandbox: a path saved
/// inside it reads `/run/host/var/home/...`, outside it `/var/home/...`
/// (#4709).
#[cfg(not(target_arch = "wasm32"))]
fn host_path_variants(path: &Path) -> Vec<PathBuf> {
    use std::path::Component;
    let mut clean = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                if !matches!(clean.components().next_back(), None | Some(Component::RootDir | Component::Prefix(_))) {
                    clean.pop();
                }
            }
            Component::CurDir => {}
            c => clean.push(c),
        }
    }
    let mut out = vec![clean.clone()];
    if let Ok(rest) = clean.strip_prefix("/run/host") {
        out.push(Path::new("/").join(rest));
    } else if clean.has_root() && !clean.starts_with("/run") {
        out.push(Path::new("/run/host").join(clean.strip_prefix("/").unwrap_or(&clean)));
    }
    out
}

/// Give a block record its BLOCK / ENDBLK markers, linked through the
/// record's marker handles. The DWG writer emits the markers the record
/// points at; a record left pointing at a null handle is written with
/// handle 0, which makes the whole drawing unreadable elsewhere.
pub fn ensure_block_entities(doc: &mut Document, block_name: &str) {
    let Some((owner, begin, end, path)) = doc.block_records.get(block_name).map(|br| {
        (
            br.handle,
            br.block_entity_handle,
            br.block_end_handle,
            br.xref_path.clone(),
        )
    }) else {
        return;
    };
    if begin.is_null() || !matches!(doc.get_entity(begin), Some(EntityType::Block(_))) {
        let handle = doc.allocate_handle();
        let mut block = Block::new(block_name, Vector3::zero());
        if !path.is_empty() {
            block = block.with_xref_path(&path);
        }
        block.common.handle = handle;
        block.common.owner_handle = owner;
        let _ = doc.add_entity(EntityType::Block(Box::new(block)));
        if let Some(br) = doc.block_records.get_mut(block_name) {
            br.block_entity_handle = handle;
        }
    }
    if end.is_null() || !matches!(doc.get_entity(end), Some(EntityType::BlockEnd(_))) {
        let handle = doc.allocate_handle();
        let mut block_end = BlockEnd::new();
        block_end.common.handle = handle;
        block_end.common.owner_handle = owner;
        let _ = doc.add_entity(EntityType::BlockEnd(block_end));
        if let Some(br) = doc.block_records.get_mut(block_name) {
            br.block_end_handle = handle;
        }
    }
}

/// Re-point a source doc's draw-order tables at the merged blocks/handles, so
/// an explicit DRAWORDER inside the source survives the merge.
fn copy_xref_sortents(
    doc: &mut Document,
    xref_doc: &Document,
    target_owner: Handle,
    br_handle_map: &HashMap<Handle, Handle>,
    entity_handle_map: &HashMap<Handle, Handle>,
) {
    use document::objects::{ObjectType, SortEntitiesTable};
    let xref_ms_handle = xref_doc.header.model_space_block_handle;
    for obj in xref_doc.objects.values() {
        let ObjectType::SortEntitiesTable(t) = obj else {
            continue;
        };
        if t.is_empty() {
            continue;
        }
        let new_block = if t.block_owner_handle == xref_ms_handle {
            target_owner
        } else if let Some(&h) = br_handle_map.get(&t.block_owner_handle) {
            h
        } else {
            continue;
        };
        let mut nt = SortEntitiesTable::new();
        nt.handle = doc.allocate_handle();
        nt.block_owner_handle = new_block;
        for e in t.entries() {
            let Some(&ne) = entity_handle_map.get(&e.entity_handle) else {
                continue;
            };
            let ns = entity_handle_map
                .get(&e.sort_handle)
                .copied()
                .unwrap_or(e.sort_handle);
            nt.add_entry(ne, ns);
        }
        if !nt.is_empty() {
            doc.objects
                .insert(nt.handle, ObjectType::SortEntitiesTable(nt));
        }
    }
}

/// Merge an external-reference document into `doc`'s xref block.
///
/// Copies the xref's model-space entities into the host xref block, AND
/// (crucially for correct rendering) merges the xref's layer / linetype
/// tables and any *nested* block records into the host doc under prefixed
/// names ("{xref_name}|{symbol_name}"). Without this remapping, every
/// xref entity using ByLayer resolves against the host doc's layer table
/// — which doesn't know about the xref's layers — and silently falls
/// back to WHITE / 1 px line weight. AutoCAD's BIND command uses the
/// same naming scheme.
fn merge_xref_into_block(
    doc: &mut Document,
    xref_block_name: &str,
    br_handle: Handle,
    xref_doc: Document,
) {
    merge_xref_block_content(doc, xref_block_name, br_handle, xref_doc, true);
}

fn merge_xref_display_block(
    doc: &mut Document,
    xref_block_name: &str,
    br_handle: Handle,
    xref_doc: Document,
) {
    merge_xref_block_content(doc, xref_block_name, br_handle, xref_doc, false);
}

fn merge_xref_block_content(
    doc: &mut Document,
    xref_block_name: &str,
    br_handle: Handle,
    mut xref_doc: Document,
    track: bool,
) {
    let prefix = xref_block_name;

    // Fields in a reference show the host's values (its DWGNAME, …), not the
    // ones the referenced file computed for itself when it was read.
    crate::entities::field::update_xref_fields(&mut xref_doc, doc);

    // Carry the xref's INSUNITS onto the host BlockRecord. Used at INSERT
    // time so the inserted xref scales to the host's units (INSUNITS).
    let src_insunits = xref_doc.header.insertion_units;
    if let Some(br) = doc.block_records.iter_mut().find(|b| b.handle == br_handle) {
        br.units = src_insunits;
    }

    // ── Symbol tables + definitions (shared helper) ─────────────────────
    // Same prefixed scheme as before ("{xref}|{sym}"); the helper additionally
    // imports text styles, dim styles, and IMAGE/UNDERLAY definitions.
    let mut naming = SymbolNaming::MergePipe {
        prefix: prefix.to_string(),
    };
    let maps = import_xref_symbols(doc, &xref_doc, &mut naming);
    // Display definitions are temporary. Tag only imported copies, never the
    // definitions the host owns or the permanent copies made by BIND.
    for handle in maps.image_defs.values() {
        if let Some(document::objects::ObjectType::ImageDefinition(def)) =
            doc.objects.get_mut(handle)
        {
            def.owner = br_handle;
        }
    }
    for handle in maps.underlay_defs.values() {
        if let Some(document::objects::ObjectType::UnderlayDefinition(def)) =
            doc.objects.get_mut(handle)
        {
            if def.underlay_type == document::entities::UnderlayType::Pdf {
                def.owner_handle = br_handle;
            }
        }
    }
    // Dependent layers and linetypes carry the xref flag and their owning
    // reference, the way the file stores them; without it the host writes
    // plain records with a "|" in the name, which other readers reject.
    // Layer 0 and Defpoints map to the host's own layers, which stay plain.
    for (source, name) in &maps.layers {
        if name.eq_ignore_ascii_case(source) {
            continue;
        }
        if let Some(layer) = doc.layers.get_mut(name) {
            layer.flags.xref_dependent = true;
            layer.xref_block_record_handle = br_handle;
        }
        if let (Some(style), Ok(mut styles)) =
            (maps.layer_plot_styles.get(name), xref_layer_plot_styles().lock())
        {
            styles.insert((br_handle, name.to_uppercase()), style.clone());
        }
    }
    for name in maps.linetypes.values() {
        if let Some(linetype) = doc.line_types.get_mut(name) {
            linetype.xref_dependent = true;
            linetype.xref_block_record_handle = br_handle;
        }
    }

    // ── Entities (shared helper) ────────────────────────────────────────
    // The unremapped-handle count is ignored on the load path (BIND reports
    // it per bind).
    let (_, entity_handle_map) = merge_source_entities(doc, &xref_doc, br_handle, &maps);
    if track {
        if let Ok(mut merged) = merged_copies().lock() {
            merged.insert(br_handle, entity_handle_map.clone());
        }
        link_stored_references(doc, br_handle, &entity_handle_map);
    }

    // ── Draw-order overrides (shared helper) ──────────────────────────────
    copy_xref_sortents(
        doc,
        &xref_doc,
        br_handle,
        &maps.br_handles,
        &entity_handle_map,
    );
}

/// Source entities in display order: each block record's `entity_handles`
/// chain is the draw order inside that block, while the flat entity list is
/// stream order — merging in stream order scrambles the source's own stacking
/// (fills over outlines etc.), since the host ranks draw order by the
/// freshly-allocated handles. Entities missing from every chain keep their
/// stream order at the end. BLOCK/BlockEnd markers are excluded. Buffer only
/// the order so the merge needs just one cloned entity at a time.
fn ordered_source_entities(xref_doc: &Document) -> impl Iterator<Item = (Handle, EntityType)> + '_ {
    let mut ordered: Vec<Handle> = Vec::new();
    let mut seen: HashSet<Handle> = HashSet::default();
    for br in xref_doc.block_records.iter() {
        for &h in &br.entity_handles {
            if seen.insert(h) {
                ordered.push(h);
            }
        }
    }
    for e in xref_doc.entities() {
        let h = e.common().handle;
        if seen.insert(h) {
            ordered.push(h);
        }
    }
    ordered
        .into_iter()
        .filter_map(|h| xref_doc.get_entity(h).map(|e| (h, e)))
        .filter(|(_, e)| !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_)))
        .map(|(h, e)| (h, e.clone()))
}

fn xref_clips(source: &Document) -> Vec<ocs_session::clipboard::ClipExtObjects> {
    // Extension dictionaries can be large even on drawings without XCLIP.
    // Every captured clip must include a spatial filter from this object store.
    if !source
        .objects
        .values()
        .any(|o| matches!(o, document::objects::ObjectType::SpatialFilter(_)))
    {
        return Vec::new();
    }

    // Clip objects are owned by occurrences, not by their block definition.
    // Reuse the clipboard's object graph capture/remapping, retaining raw
    // matrices and inversion records rather than recreating a planar boundary.
    let clip_owners: Vec<_> = source
        .entities()
        .filter(|entity| {
            matches!(entity, EntityType::Insert(_)) && entity.common().xdictionary_handle.is_some()
        })
        .cloned()
        .collect();
    ocs_session::clipboard::ClipboardDeps::capture_extension_objects(source, &clip_owners)
        .into_iter()
        .filter(|capture| {
            capture.attribute_index.is_none()
                && capture.objects.iter().any(|(_, object)| {
                    matches!(object, document::objects::ObjectType::SpatialFilter(_))
                })
        })
        .collect()
}

/// Merge one source doc's entities into `target`, routing model-space content
/// into `target_br` and nested-block content into its imported counterpart
/// (`maps.br_handles`). Returns the unremapped-handle count and the old→new
/// entity handle map for the sortents copy.
fn merge_source_entities(
    target: &mut Document,
    source: &Document,
    target_br: Handle,
    maps: &XrefSymbolMaps,
) -> (usize, HashMap<Handle, Handle>) {
    let source_ms_handle = source.header.model_space_block_handle;
    let clips = xref_clips(source);
    let clip_handles: HashSet<_> = clips
        .iter()
        .map(|capture| capture.src_entity_handle)
        .collect();
    let mut entity_handle_map: HashMap<Handle, Handle> = HashMap::default();
    let mut associative = Vec::new();
    let mut unremapped = 0usize;
    for (old_h, mut entity) in ordered_source_entities(source) {
        // Remap every symbol reference so the host's resolver hits the copies
        // just imported (load path ignores the unremapped count; BIND reports
        // it per bind).
        unremapped += remap_xref_entity(target, &mut entity, maps);
        // Route entity to the correct host block record. Entities owned by
        // the source model_space land in the target block; entities owned by
        // one of the nested BRs land in its imported counterpart.
        // Paper-space / unknown owners are skipped.
        let old_owner = entity.common().owner_handle;
        let new_owner = if old_owner == source_ms_handle {
            let base = source.header.model_space_insertion_base;
            // A zero base (the common XREF case) makes the translate an
            // identity — but for ACIS volume entities `translate` still parses
            // and re-serializes every body's SAB to recompose the placement
            // (measured at ~1.9 s across the five-file Clinic XREF set), so
            // skip it outright when there is nothing to apply.
            if base != Vector3::ZERO {
                crate::entities::insert::translate_member(&mut entity, base * -1.0);
            }
            target_br
        } else if maps.kept_blocks.contains(&old_owner) {
            continue;
        } else if let Some(&h) = maps.br_handles.get(&old_owner) {
            h
        } else {
            continue;
        };
        entity.common_mut().owner_handle = new_owner;
        if clip_handles.contains(&old_h) {
            // The source root is a foreign handle until its own graph is copied.
            entity.common_mut().xdictionary_handle = None;
        }
        // Clear the foreign handle so document assigns a new one.
        set_handle(&mut entity, Handle::NULL);
        let linked = matches!(&entity, EntityType::Hatch(h) if h.is_associative);
        if let Ok(new_h) = target.add_entity(entity) {
            entity_handle_map.insert(old_h, new_h);
            if linked {
                associative.push(new_h);
            }
        }
    }
    remap_hatch_links(target, &associative, &entity_handle_map, true);
    if clips.is_empty() {
        return (unremapped, entity_handle_map);
    }
    let mut records: std::collections::HashMap<_, _> = maps
        .br_handles
        .iter()
        .map(|(&old, &new)| (old, new))
        .collect();
    records.extend(entity_handle_map.iter().map(|(&old, &new)| (old, new)));
    for capture in clips {
        let Some(&owner) = entity_handle_map.get(&capture.src_entity_handle) else {
            continue;
        };
        if let Some(root) = ocs_session::clipboard::kernel::recreate_ext_subtree(
            target,
            &capture,
            Some(owner),
            &records,
        ) {
            if let Some(entity) = target.get_entity_mut(owner) {
                entity.common_mut().xdictionary_handle = Some(root);
            }
        }
    }
    (unremapped, entity_handle_map)
}

/// Set the handle field of any entity variant.
fn set_handle(entity: &mut EntityType, h: Handle) {
    entity.common_mut().handle = h;
}

pub use crate::entities::xref_info::{XrefInfo, XrefStatus};
/// Re-exported so CLI + tests share one derivation with the model.
pub use crate::io::xref_model::child_key;

/// Direct (host-owned) reference target for a top-level key.
///
/// Nested child keys are stable hashes, never handle values, so they resolve
/// to `None` here — callers treat that as "not directly actionable".
enum RefTarget {
    DwgXref { handle: Handle, name: String },
    Image { handle: Handle, name: String },
    Pdf { handle: Handle, name: String },
    PointCloud { handle: Handle, name: String },
}

fn find_target(doc: &Document, key: u64) -> Option<RefTarget> {
    for br in doc.block_records.iter() {
        if (br.flags.is_xref || br.flags.is_xref_overlay) && br.handle.value() == key {
            return Some(RefTarget::DwgXref {
                handle: br.handle,
                name: br.name.clone(),
            });
        }
    }
    for (handle, obj) in doc.objects.iter() {
        use document::objects::ObjectType;
        match obj {
            ObjectType::ImageDefinition(def) if handle.value() == key => {
                return Some(RefTarget::Image {
                    handle: *handle,
                    name: rename::image_names(doc)
                        .get(handle)
                        .copied()
                        .unwrap_or(&def.file_name)
                        .to_owned(),
                });
            }
            ObjectType::ClassObject(object) if handle.value() == key => {
                if let document::objects::ClassObjectData::PointCloudDefinitionEx(def) =
                    &object.data
                {
                    return Some(RefTarget::PointCloud {
                        handle: *handle,
                        name: def.source_filename.clone(),
                    });
                }
            }
            ObjectType::UnderlayDefinition(def) if handle.value() == key => {
                return Some(RefTarget::Pdf {
                    handle: *handle,
                    name: if def.name.trim().is_empty() {
                        def.file_path.clone()
                    } else {
                        def.name.clone()
                    },
                });
            }
            _ => {}
        }
    }
    None
}

/// Drop merged content for one xref without removing its definition.
///
/// Deletes every entity whose `owner_handle` is the xref BlockRecord handle
/// plus that block's draw-order tables; the BlockRecord (flags, path) stays.
/// Image/PDF keys need no doc mutation (session-unloaded covers them) and
/// return `Ok`. Unknown (nested-hash) keys error — nested rows are never
/// directly unloadable.
pub fn unload_reference(doc: &mut Document, key: u64) -> Result<String, String> {
    unload_reference_inner(doc, key, false)
}

fn unload_reference_inner(doc: &mut Document, key: u64, empty: bool) -> Result<String, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { handle, name } => {
            if ifc_slice::source_keys(doc, handle).is_some() {
                store_references_by_source(doc, handle);
            }
            let owned = if empty {
                Vec::new()
            } else {
                doc.entities()
                    .filter(|e| e.common().owner_handle == handle)
                    .map(|e| e.common().handle)
                    .collect()
            };
            let owned_set: HashSet<Handle> = owned.iter().copied().collect();
            remove_entities(doc, owned);
            // Prune the membership chain so the block reads back empty.
            if let Some(br) = doc.block_records.iter_mut().find(|b| b.handle == handle) {
                br.entity_handles.retain(|h| !owned_set.contains(h));
            }
            // Drop draw-order overrides owned by the unloaded block.
            {
                use document::objects::ObjectType;
                let dead: Vec<Handle> = doc
                    .objects
                    .iter()
                    .filter_map(|(h, o)| match o {
                        ObjectType::SortEntitiesTable(t) if t.block_owner_handle == handle => {
                            Some(*h)
                        }
                        _ => None,
                    })
                    .collect();
                for h in dead {
                    doc.objects.remove(&h);
                }
            }
            Ok(name)
        }
        RefTarget::Image { name, .. } => Ok(name),
        // A PDF keeps its unloaded state on the definition (saved with it).
        RefTarget::Pdf { handle, name } => {
            if let Some(document::objects::ObjectType::UnderlayDefinition(def)) =
                doc.objects.get_mut(&handle)
            {
                def.unloaded = true;
            }
            Ok(name)
        }
        // So does a point cloud (its definition's loaded flag).
        RefTarget::PointCloud { handle, name } => {
            set_point_cloud_loaded(doc, handle, false);
            Ok(name)
        }
    }
}

/// A point cloud definition's loaded flag (Unload / Reload).
pub fn set_point_cloud_loaded(doc: &mut Document, handle: Handle, loaded: bool) {
    if let Some(document::objects::ObjectType::ClassObject(object)) = doc.objects.get_mut(&handle) {
        if let document::objects::ClassObjectData::PointCloudDefinitionEx(def) = &mut object.data {
            def.is_loaded = loaded;
        }
    }
}

/// Detach one direct reference: erase all its instances, delete the
/// BlockRecord/definition and this xref's `name|*` dependent symbols.
///
/// - Nested keys (stable hashes, no direct definition) have no `find_target`
///   hit → `Err`. The CLI maps entries with `parent_key.is_some()` to the
///   "cannot detach nested" message with the entry name.
/// - INSERT erase walks the flat store, which holds block-owned entities too
///   (SPIKE2 item 6), so instances inside other block definitions are covered.
/// - Images/PDFs: remove the definition object plus every entity referencing
///   it by handle.
pub fn detach_reference(doc: &mut Document, key: u64) -> Result<String, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { handle, name } => {
            if ifc_slice::is_ifc(Path::new(
                &doc.block_records
                    .get(&name)
                    .ok_or("Missing XREF block")?
                    .xref_path,
            )) {
                ifc_slice::continuity::storage::remove_snapshot(doc, handle)?;
            }
            // (b) erase ALL INSERT instances (flat store includes block-owned).
            let inserts: Vec<Handle> = doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::Insert(ins) if ins.block_name.eq_ignore_ascii_case(&name) => {
                        Some(e.common().handle)
                    }
                    _ => None,
                })
                .collect();
            for h in inserts {
                doc.remove_entity(h);
            }
            // Merged content owned by the xref block.
            let owned: Vec<Handle> = doc
                .entities()
                .filter(|e| e.common().owner_handle == handle)
                .map(|e| e.common().handle)
                .collect();
            remove_entities(doc, owned);
            // (c) `name|*` dependents for THIS xref only (case-insensitive).
            remove_pipe_symbols(doc, &name);
            // Draw-order tables owned by the detached block.
            {
                use document::objects::ObjectType;
                let dead: Vec<Handle> = doc
                    .objects
                    .iter()
                    .filter_map(|(h, o)| match o {
                        ObjectType::SortEntitiesTable(t) if t.block_owner_handle == handle => {
                            Some(*h)
                        }
                        _ => None,
                    })
                    .collect();
                for h in dead {
                    doc.objects.remove(&h);
                }
            }
            doc.block_records.remove(&name);
            Ok(name)
        }
        RefTarget::Image { handle, name } => {
            let refs: Vec<Handle> = doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::RasterImage(img) if img.definition_handle == Some(handle) => {
                        Some(e.common().handle)
                    }
                    _ => None,
                })
                .collect();
            for h in refs {
                doc.remove_entity(h);
            }
            rename::remove_image_name(doc, handle);
            doc.objects.remove(&handle);
            Ok(name)
        }
        RefTarget::Pdf { handle, name } => {
            let refs: Vec<Handle> = doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::Underlay(ul) if ul.definition_handle == handle => {
                        Some(e.common().handle)
                    }
                    _ => None,
                })
                .collect();
            for h in refs {
                doc.remove_entity(h);
            }
            doc.objects.remove(&handle);
            Ok(name)
        }
        // The clouds, their reactors, the definition and its dictionary
        // entry.
        RefTarget::PointCloud { handle, name } => {
            use document::entities::ExtendedEntityData;
            let clouds: Vec<(Handle, Handle)> = doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::Extended(extended) => match &extended.data {
                        ExtendedEntityData::PointCloudEx(data)
                            if data.definition_handle == handle =>
                        {
                            Some((e.common().handle, data.reactor_handle))
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            for (cloud, reactor) in clouds {
                doc.remove_entity(cloud);
                doc.objects.remove(&reactor);
            }
            for object in doc.objects.values_mut() {
                if let document::objects::ObjectType::Dictionary(dictionary) = object {
                    dictionary.entries.retain(|(_, h)| *h != handle);
                }
            }
            doc.objects.remove(&handle);
            Ok(name)
        }
    }
}

/// Marks a point cloud definition (by handle) among the references made
/// relative on the drawing's first save.
pub const POINT_CLOUD_KEY: &str = "pointcloud:";

#[cfg(test)]
mod tests;

#[cfg(test)]
mod web_registry_tests;

/// Same actual resolver, returning drawing-owned upgrade previews to the UI.
/// Callers without this sink keep the old XREF intact and receive diagnostics.
pub fn resolve_xrefs_for_keys_with_ifc_upgrades(
    doc: &mut Document,
    base: &Path,
    keys: &HashSet<Handle>,
    session: Option<&ocs_save::IfccadSession>,
) -> (
    Vec<XrefInfo>,
    Vec<ifc_slice::continuity::runtime::PendingUpgrade>,
) {
    let mut upgrades = vec![];
    let infos = resolve_xrefs_with_ifc_batch(
        doc,
        base,
        None,
        ResolveScope {
            only: Some(keys),
            honor_unloaded: false,
            session,
        },
        ifc_slice::ReadBatch::default(),
        Some(&mut upgrades),
    );
    (infos, upgrades)
}

pub fn resolve_xrefs_with_ifc_upgrades(doc:&mut Document,base:&Path)
    ->(Vec<XrefInfo>,Vec<ifc_slice::continuity::runtime::PendingUpgrade>) {
    let mut upgrades=vec![];
    let infos=resolve_xrefs_with_ifc_batch(doc,base,None,ResolveScope{only:None,honor_unloaded:false,session:None},ifc_slice::ReadBatch::default(),Some(&mut upgrades));
    (infos,upgrades)
}
