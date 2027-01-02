//! The reference list: one row for each file that the drawing names.

use super::*;
use crate::io::xref_model::{
    decide_status, RefBaseline, RefKind, RefStatus, RefType, ReferenceEntry, UnloadKey,
};
use document::objects::ObjectType;

/// Unified reference list for the XREF manager.
///
/// Scans `doc` for DWG xref block-records, RasterImage-linked image
/// definitions, and PDF underlay definitions. `saved_path` is always the raw
/// stored string verbatim; `found_at`/`size_bytes`/`modified` come from
/// [`resolve_path`] against `base_dir`. Keys in `unloaded` come back as
/// `Unloaded` (loaded=false) without touching the filesystem.
///
/// `prev` holds per-key load baselines, including unresolved drawings (see
/// [`RefStatCache`](crate::io::xref_model::RefStatCache)). A newly accessible
/// drawing awaits reload if the last read failed. Otherwise a timestamp
/// change of more than one second in either direction makes a row `Stale`.
/// Nested children whose host entry is `NotFound`/`Failed` report
/// `Orphaned` (overriding `Loaded`).
///
/// Key namespacing: top-level keys are host handle values (unchanged).
/// Nested child keys are
/// [`child_key`](crate::io::xref_model::child_key)`(parent_key, name,
/// saved_path)` so foreign handles that collide with host handles never
/// alias a host row. Both `collect_entries` and the palette refresh path go
/// through this fn, and the palette keys rows off `(key, saved_path)`, so
/// nested rows keep resolving.
///
/// Nested rows use the same finite production traversal as dependent graphics.
/// Parsed resources and the active ancestor chain remain separate, so shared
/// descendants are not cycles. A direct self-reference reports Circular on its
/// own row; a closing edge deeper in the graph reports it on that nested row.
/// Native sessions replace filesystem-derived rows with their owner-scoped report.
pub fn collect_entries(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    collect_entries_with_prev(doc, base_dir, unloaded, &std::collections::HashMap::new())
}

/// [`collect_entries`] with a load-time mtime baseline for `Stale` detection.
/// See [`collect_entries`] for the full contract.
pub fn collect_entries_with_prev(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
    prev: &std::collections::HashMap<u64, crate::io::xref_model::RefBaseline>,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    collect_entries_impl(doc, base_dir, unloaded, prev, true)
}

/// The rows of the drawing's own references, without those below them: no
/// file is read for it, so it is quick enough before every plot. A drawing
/// reference that the drawing does not place itself is Unreferenced here.
pub fn collect_own_entries(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
    prev: &std::collections::HashMap<u64, crate::io::xref_model::RefBaseline>,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    let listing = Listing {
        doc,
        base_dir,
        unloaded,
        prev,
    };
    let mut entries: Vec<ReferenceEntry> = Vec::new();
    let xref_owners = listing.list_drawings(&mut entries);
    if !entries.is_empty() {
        let placed = hierarchy::placed_drawings(doc);
        for entry in entries.iter_mut().filter(|entry| !placed.contains(&entry.key)) {
            entry.status = RefStatus::Unreferenced;
        }
    }
    listing.list_images(&xref_owners, &mut entries);
    listing.list_underlays(&xref_owners, &mut entries);
    listing.list_point_clouds(&mut entries);
    entries
}

/// Apply explicit per-tab source choices to the existing manager/report rows.
pub fn apply_native_source_status(
    entries: &mut Vec<crate::io::xref_model::ReferenceEntry>,
    session: Option<&ocs_save::IfccadSession>,
) {
    use crate::io::xref_model::{RefKind, RefStatus};
    let Some(session) = session else {
        return;
    };
    let roots: HashSet<u64> = session
        .nested_source_rows()
        .iter()
        .map(|(h, _)| h.value())
        .collect();
    let mut remove: HashSet<u64> = HashSet::default();
    loop {
        let before = remove.len();
        for entry in entries.iter() {
            if entry
                .parent_key
                .is_some_and(|p| roots.contains(&p) || remove.contains(&p))
            {
                remove.insert(entry.key);
            }
        }
        if before == remove.len() {
            break;
        }
    }
    entries.retain(|e| !remove.contains(&e.key));
    for entry in entries.iter_mut() {
        if entry.kind != RefKind::DwgXref || entry.parent_key.is_some() {
            continue;
        }
        if let Some(source) = session.external_source(Handle::new(entry.key)) {
            entry.owner_resource = Some(1);
            entry.source_id = Some(source.id.0);
        }
        if let Some(source) =
            session.external_source_bytes(Handle::new(entry.key), &entry.saved_path)
        {
            entry.found_at = Some(source.file_name);
            entry.size_bytes = Some(source.bytes.len() as u64);
            if entry.status != RefStatus::Unloaded {
                // Resource 1 is the current drawing, explicitly reused in the
                // browser. Report its cycle on this authored row, not a fake child.
                if source.resource_id == 1 {
                    entry.status = RefStatus::Circular;
                    entry.diagnostic = Some(
                        "Circular XREF: direct self-reference interrupted for this session".into(),
                    );
                } else if entry.status != RefStatus::Circular {
                    entry.status = RefStatus::Loaded;
                }
            }
        } else if cfg!(target_arch = "wasm32")
            && session.external_source(Handle::new(entry.key)).is_some()
        {
            entry.found_at = None;
            entry.size_bytes = None;
            if entry.status != RefStatus::Unloaded {
                entry.status = RefStatus::NotFound;
            }
        }
    }
    let active_roots: HashSet<u64> = entries
        .iter()
        .filter(|e| {
            e.parent_key.is_none()
                && e.status != RefStatus::Unloaded
                && e.status != RefStatus::NotFound
        })
        .map(|e| e.key)
        .collect();
    for (root, row) in session.nested_source_rows() {
        if !active_roots.contains(&root.value()) {
            continue;
        }
        let entry = reference_entry_from_row(row);
        entries.push(entry);
    }
}

/// Size and modification time of a file: what a remembered read of it is
/// checked against. `None` on the web and for a file that cannot be read, so
/// nothing is reused there.
pub fn file_stamp(path: &str) -> Option<(u64, std::time::SystemTime)> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.len(), meta.modified().ok()?))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        None
    }
}

/// One directly referenced drawing as the reference list walks it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct NestedScanKey {
    pub(super) path: String,
    pub(super) root_key: u64,
    pub(super) locator: String,
    pub(super) host: Option<String>,
}

pub(super) type FileStamp = (u64, std::time::SystemTime);

/// What walking a referenced drawing found, with the files it read.
#[derive(Default)]
pub(super) struct NestedScan {
    pub(super) stamps: Vec<(String, FileStamp)>,
    pub(super) missing: Vec<(PathBuf, String)>,
    pub(super) circular_root: bool,
    pub(super) diagnostic: Option<String>,
    pub(super) rows: Vec<ocs_save::ExternalReferenceRow>,
}

// Charge one unit per root and nested row. Cap the charge per tree so
// even large trees retain the old capacity of 64 roots. A drawing with
// only leaf references can reuse up to 8192 walks.
const MAX_SCAN_WEIGHT: usize = 128;
const SCAN_BUDGET: usize = 64 * MAX_SCAN_WEIGHT;

impl NestedScan {
    fn weight(&self) -> usize {
        (1 + self.rows.len()).min(MAX_SCAN_WEIGHT)
    }

    pub(super) fn is_current(&self) -> bool {
        self.stamps
            .iter()
            .all(|(path, stamp)| file_stamp(path) == Some(*stamp))
            && self
                .missing
                .iter()
                .all(|(dir, locator)| resolve_path(locator, dir).is_none())
    }
}

/// The palette walks every root after each edit. Clearing the entire cache
/// at a fixed root count turned a large drawing into a miss on every pass.
pub(super) struct NestedScanCache {
    scans: lru::LruCache<NestedScanKey, Arc<NestedScan>>,
    weight: usize,
    budget: usize,
}

impl NestedScanCache {
    pub(super) fn new(budget: usize) -> Self {
        Self {
            scans: lru::LruCache::unbounded(),
            weight: 0,
            budget,
        }
    }

    pub(super) fn get(&mut self, key: &NestedScanKey) -> Option<Arc<NestedScan>> {
        self.scans.get(key).cloned()
    }

    pub(super) fn insert(&mut self, key: NestedScanKey, scan: Arc<NestedScan>) {
        self.weight += scan.weight();
        if let Some(old) = self.scans.put(key, scan) {
            self.weight -= old.weight();
        }
        while self.weight > self.budget {
            let Some((_, old)) = self.scans.pop_lru() else {
                break;
            };
            self.weight -= old.weight();
        }
    }
}

/// Reuse the reference palette's already-read tree for a read-only pick.
/// A handle alone is not unique across open documents.
pub fn cached_nested_entries_for_root(
    doc: &Document,
    root_key: u64,
    saved_path: &str,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    let Some(host) = doc.source_path.as_deref() else {
        return Vec::new();
    };
    let snapshot = {
        let cache = nested_scans().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let found = cache.scans.iter().find(|(k, _)| {
            k.root_key == root_key && k.locator == saved_path && k.host.as_deref() == Some(host)
        }).map(|(_, v)| Arc::clone(v));
        found
    };
    snapshot.map(|scan| scan.rows.iter().cloned().map(reference_entry_from_row).collect())
        .unwrap_or_default()
}

pub(super) fn nested_scans() -> &'static Mutex<NestedScanCache> {
    static SCANS: OnceLock<Mutex<NestedScanCache>> = OnceLock::new();
    SCANS.get_or_init(|| Mutex::new(NestedScanCache::new(SCAN_BUDGET)))
}

/// Recheck missing DWGs relative to their owner even if the parent is unchanged.
pub(super) fn remember_nested_scan(
    key: NestedScanKey,
    root_stamp: Option<(u64, std::time::SystemTime)>,
    mut scan: NestedScan,
) -> Arc<NestedScan> {
    let Some(stamp) = root_stamp else {
        return Arc::new(scan);
    };
    scan.stamps.push((key.path.clone(), stamp));
    let mut owners = HashMap::default();
    owners.insert(key.root_key, key.path.as_str());
    for row in &scan.rows {
        // Media have their paths rechecked on every report, independently of this walk.
        if !matches!(row.kind, ocs_save::ExternalReferenceKind::Drawing) {
            continue;
        }
        if row.status == "Unloaded" {
            continue;
        }
        let Some(found) = &row.found_at else {
            if row.status != "NotFound" {
                return Arc::new(scan);
            }
            let Some(dir) = owners
                .get(&row.parent_key)
                .and_then(|p| Path::new(p).parent())
            else {
                return Arc::new(scan);
            };
            // Use the same locator conversion and search policy as the graph resolver.
            let Ok(locator) = document::external_source_location_from_cad_path(&row.locator)
                .and_then(|l| document::external_source_location_to_cad_path(&l))
            else {
                return Arc::new(scan);
            };
            scan.missing.push((dir.to_owned(), locator));
            continue;
        };
        owners.insert(row.key, found.as_str());
        let Some(stamp) = file_stamp(found) else {
            return Arc::new(scan);
        };
        scan.stamps.push((found.clone(), stamp));
    }
    let scan = Arc::new(scan);
    nested_scans()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key, Arc::clone(&scan));
    scan
}

fn reference_entry_from_row(
    mut row: ocs_save::ExternalReferenceRow,
) -> crate::io::xref_model::ReferenceEntry {
    use crate::io::xref_model::{RefKind, RefStatus};
    graph::refresh_media(&mut row);
    let kind = match row.kind {
        ocs_save::ExternalReferenceKind::Drawing => RefKind::DwgXref,
        ocs_save::ExternalReferenceKind::Image(_) => RefKind::Image,
        ocs_save::ExternalReferenceKind::Pdf(_) => RefKind::Underlay,
    };
    let mut entry = crate::io::xref_model::ReferenceEntry::new(row.key, row.name, kind);
    entry.parent_key = Some(row.parent_key);
    entry.saved_path = row.locator;
    entry.found_at = row.found_at;
    entry.owner_resource = row.owner_resource;
    entry.source_id = (kind == RefKind::DwgXref).then_some(row.source_id);
    entry.diagnostic = row.diagnostic;
    entry.status = match row.status.as_str() {
        "Loaded" => RefStatus::Loaded,
        "Circular" => RefStatus::Circular,
        "Unloaded" => RefStatus::Unloaded,
        "Failed" => RefStatus::Failed,
        "Stale" => RefStatus::Stale,
        "Unreferenced" => RefStatus::Unreferenced,
        _ => RefStatus::NotFound,
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(meta) = entry
        .found_at
        .as_ref()
        .and_then(|path| std::fs::metadata(path).ok())
    {
        entry.size_bytes = Some(meta.len());
        entry.modified = meta.modified().ok();
    }
    entry
}

/// Resolve one host-owned row without applying the manager's nested-row
/// deduplication filter. A direct, uninserted record can intentionally be
/// hidden by that filter immediately after a path edit; lifecycle responses
/// still need to serialize the row they just changed.
pub fn collect_direct_entry_with_prev(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
    prev: &std::collections::HashMap<u64, crate::io::xref_model::RefBaseline>,
    key: u64,
) -> Option<crate::io::xref_model::ReferenceEntry> {
    collect_entries_impl(doc, base_dir, unloaded, prev, false)
        .into_iter()
        .find(|entry| entry.key == key && entry.parent_key.is_none())
}

/// What the rows of the reference list are made from.
#[derive(Clone, Copy)]
struct Listing<'a> {
    doc: &'a document::Document,
    base_dir: &'a Path,
    unloaded: &'a std::collections::HashSet<UnloadKey>,
    prev: &'a std::collections::HashMap<u64, RefBaseline>,
}

impl Listing<'_> {
    /// The drawing references. Returns the blocks that belong to one.
    fn list_drawings(&self, entries: &mut Vec<ReferenceEntry>) -> HashSet<Handle> {
        let Self {
            doc,
            base_dir,
            unloaded,
            prev,
        } = *self;
        let mut xref_owners: HashSet<Handle> = HashSet::default();
        for br in doc.block_records.iter() {
            let is_xref = br.flags.is_xref || br.flags.is_xref_overlay;
            // A picture can also belong to a nested block copied by import_xref_symbols.
            if is_xref || br.flags.is_external {
                xref_owners.insert(br.handle);
            }
            if !is_xref {
                continue;
            }
            let key = br.handle.value();
            let mut entry = ReferenceEntry::new(key, br.name.clone(), RefKind::DwgXref);
            entry.ref_type = if br.flags.is_xref_overlay {
                RefType::Overlay
            } else {
                RefType::Attach
            };
            entry.saved_path = br.xref_path.clone();
            if unloaded.contains(&UnloadKey::Direct(key)) {
                entry.status = RefStatus::Unloaded;
                resolve_only(&mut entry, &br.xref_path, base_dir);
            } else {
                stat_into(&mut entry, &br.xref_path, base_dir);
                entry.status =
                    decide_status(entry.status, entry.modified, prev.get(&key).copied(), false);
            }
            entries.push(entry);
        }
        xref_owners
    }

    /// The raster images.
    fn list_images(&self, xref_owners: &HashSet<Handle>, entries: &mut Vec<ReferenceEntry>) {
        let Self {
            doc,
            base_dir,
            unloaded,
            prev,
        } = *self;
        // Include unreferenced definitions too. They are actionable file
        // references (and standard reference managers expose them) rather than
        // silently disappearing from the palette.
        // The entity retains the path resolved beside its source drawing. IMAGEDEF
        // retains the saved spelling, which can mean a different file beside the host.
        let mut referenced_images: HashMap<Handle, Option<&str>> = HashMap::default();
        for e in doc.entities() {
            if let EntityType::RasterImage(img) = e {
                if let Some(h) = img.definition_handle {
                    let source = (!cfg!(target_arch = "wasm32")
                        && xref_owners.contains(&img.common.owner_handle)
                        && Path::new(&img.file_path).is_absolute())
                    .then_some(img.file_path.as_str());
                    referenced_images.entry(h).or_insert(source);
                }
            }
        }
        let image_names = rename::image_names(doc);
        for (handle, obj) in doc.objects.iter() {
            let ObjectType::ImageDefinition(def) = obj else {
                continue;
            };
            // The current reader reports imported media with the owning DWG.
            // Older imported images without that tag still need their entity path.
            if xref_owners.contains(&def.owner) {
                continue;
            }
            let source = referenced_images.get(handle);
            let key = handle.value();
            let name = image_names
                .get(handle)
                .copied()
                .unwrap_or_else(|| file_name_only(&def.file_name));
            let mut entry = ReferenceEntry::new(key, name, RefKind::Image);
            entry.saved_path = def.file_name.clone();
            let is_unloaded = unloaded.contains(&UnloadKey::Direct(key));
            if let Some(Some(path)) = source {
                // Never substitute a same-named host file if this source disappears.
                #[cfg(not(target_arch = "wasm32"))]
                if crate::servers::allowed(path) && Path::new(path).is_file() {
                    if is_unloaded {
                        entry.found_at = Some((*path).to_owned());
                    } else {
                        record_file(&mut entry, Path::new(path));
                    }
                }
            } else if is_unloaded {
                resolve_only(&mut entry, &def.file_name, base_dir);
            } else {
                stat_into(&mut entry, &def.file_name, base_dir);
            }
            if is_unloaded {
                entry.status = RefStatus::Unloaded;
            } else {
                entry.status =
                    decide_status(entry.status, entry.modified, prev.get(&key).copied(), false);
                if source.is_none() {
                    entry.status = RefStatus::Unreferenced;
                }
            }
            entries.push(entry);
        }
    }

    /// The PDF underlays.
    fn list_underlays(&self, xref_owners: &HashSet<Handle>, entries: &mut Vec<ReferenceEntry>) {
        let Self {
            doc,
            base_dir,
            unloaded,
            prev,
        } = *self;
        // Same referenced/unreferenced split as raster images: an underlay
        // definition no entity points at lists as Unreferenced (manageable, never
        // merged) rather than vanishing from the palette.
        let mut referenced_underlays: HashSet<Handle> = HashSet::default();
        for e in doc.entities() {
            if let EntityType::Underlay(u) = e {
                if u.definition_handle.is_valid() {
                    referenced_underlays.insert(u.definition_handle);
                }
            }
        }
        for (handle, obj) in doc.objects.iter() {
            let ObjectType::UnderlayDefinition(def) = obj else {
                continue;
            };
            if xref_owners.contains(&def.owner_handle) {
                continue;
            }
            let key = handle.value();
            let name = if def.name.trim().is_empty() {
                file_name_only(&def.file_path).to_owned()
            } else {
                def.name.clone()
            };
            let mut entry = ReferenceEntry::new(key, name, RefKind::Underlay);
            entry.saved_path = def.file_path.clone();
            if def.unloaded || unloaded.contains(&UnloadKey::Direct(key)) {
                entry.status = RefStatus::Unloaded;
                resolve_only(&mut entry, &def.file_path, base_dir);
            } else {
                stat_into(&mut entry, &def.file_path, base_dir);
                entry.status =
                    decide_status(entry.status, entry.modified, prev.get(&key).copied(), false);
                if !referenced_underlays.contains(handle) {
                    entry.status = RefStatus::Unreferenced;
                }
            }
            entries.push(entry);
        }
    }

    /// The point clouds.
    fn list_point_clouds(&self, entries: &mut Vec<ReferenceEntry>) {
        let Self {
            doc,
            base_dir,
            prev,
            ..
        } = *self;
        // Listed under their definitions' names; a definition no cloud uses is
        // Unreferenced, as for images and underlays.
        let mut referenced_clouds: HashSet<Handle> = HashSet::default();
        for e in doc.entities() {
            if let EntityType::Extended(extended) = e {
                if let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data {
                    referenced_clouds.insert(data.definition_handle);
                }
            }
        }
        let cloud_names: HashMap<Handle, String> = doc
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Dictionary(dictionary) => Some(dictionary),
                _ => None,
            })
            .flat_map(|dictionary| {
                dictionary
                    .entries
                    .iter()
                    .map(|(name, handle)| (*handle, name.clone()))
            })
            .collect();
        for (handle, obj) in doc.objects.iter() {
            let ObjectType::ClassObject(object) = obj else {
                continue;
            };
            let document::objects::ClassObjectData::PointCloudDefinitionEx(def) = &object.data else {
                continue;
            };
            let key = handle.value();
            let name = cloud_names.get(handle).cloned().unwrap_or_else(|| {
                Path::new(&def.source_filename.replace('\\', "/"))
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
            let mut entry = ReferenceEntry::new(key, name, RefKind::PointCloud);
            entry.saved_path = def.source_filename.clone();
            if !def.is_loaded {
                entry.status = RefStatus::Unloaded;
                resolve_only(&mut entry, &def.source_filename, base_dir);
            } else {
                stat_into(&mut entry, &def.source_filename, base_dir);
                entry.status =
                    decide_status(entry.status, entry.modified, prev.get(&key).copied(), false);
                if !referenced_clouds.contains(handle) {
                    entry.status = RefStatus::Unreferenced;
                }
            }
            entries.push(entry);
        }
    }

    /// The references that the loaded drawings hold themselves.
    fn list_nested(&self, entries: &mut Vec<ReferenceEntry>) {
        let Self {
            doc,
            base_dir,
            unloaded,
            prev,
        } = *self;
        // Use the same typed production traversal as geometry loading. Native
        // tab reports replace these rows in apply_native_source_status, including
        // explicitly selected browser resources which have no filesystem path.
        // Take cheap references to this pass's hits before inserting misses.
        // Even when the project exceeds the budget, an early miss cannot evict
        // a later hit before we use it. Never hold the cache lock for file I/O.
        let roots: Vec<_> = {
            let mut scans = nested_scans()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            entries
                .iter()
                .filter(|e| {
                    e.kind == RefKind::DwgXref
                        && e.parent_key.is_none()
                        && matches!(e.status, RefStatus::Loaded | RefStatus::Stale)
                })
                .filter_map(|root| {
                    let key = NestedScanKey {
                        path: root.found_at.clone()?,
                        root_key: root.key,
                        locator: root.saved_path.clone(),
                        host: doc.source_path.clone(),
                    };
                    let cached = scans.get(&key);
                    Some((key, cached))
                })
                .collect()
        };
        for (key, cached) in roots {
            let root_key = key.root_key;
            let scan = match cached.filter(|scan| scan.is_current()) {
                Some(scan) => scan,
                None => {
                    let stamp = file_stamp(&key.path);
                    let mut read = read_xref_file_for_format(&key.path, base_dir, None, None);
                    if graph::prepare_read(doc, Handle::new(root_key), &key.locator, &mut read, None)
                        .is_err()
                    {
                        continue;
                    }
                    let scan = NestedScan {
                        stamps: Vec::new(),
                        missing: Vec::new(),
                        circular_root: read.circular_root,
                        diagnostic: read.graph_diagnostics.first().cloned(),
                        rows: std::mem::take(&mut read.nested_rows),
                    };
                    remember_nested_scan(key, stamp, scan)
                }
            };
            if scan.circular_root {
                if let Some(entry) = entries.iter_mut().find(|e| e.key == root_key) {
                    entry.status = RefStatus::Circular;
                    entry.diagnostic = scan.diagnostic.clone();
                }
            }
            // A walk we could not cache owns its rows outright.
            let rows = Arc::try_unwrap(scan).map_or_else(|s| s.rows.clone(), |s| s.rows);
            for row in rows {
                let mut entry = reference_entry_from_row(row);
                entry.status = decide_status(
                    entry.status,
                    entry.modified,
                    prev.get(&entry.key).copied(),
                    false,
                );
                if unloaded.contains(&UnloadKey::Nested(entry.key)) {
                    entry.status = RefStatus::Unloaded;
                }
                entries.push(entry);
            }
        }
    }
}

/// Resolve `raw` via `base_dir`; on success record `found_at`, stat
/// size/mtime, and flip the entry to Loaded. Missing/empty stays NotFound.
///
/// The filesystem stat is desktop-only by `cfg` (not a runtime check): the
/// wasm binary contains no `std::fs::metadata` call at all, so a web
/// session can never block on — or fail from — a host-filesystem probe.
/// Path-based web references resolve through the file-handle loader: a
/// source present in that registry reports Loaded here, and only truly
/// unregistered ones stay `NotFound`.
fn stat_into(entry: &mut ReferenceEntry, raw: &str, base_dir: &Path) {
    if raw.is_empty() {
        return;
    }
    // Web (and the native tests exercising it): `resolve_path` probes the
    // filesystem, which the browser does not have — consult the source
    // registry instead. A registered drawing IS loaded; its byte length
    // comes free from the in-memory bytes (no read), and there is no
    // mtime to report.
    #[cfg(any(target_arch = "wasm32", test))]
    if let Some(key) = find_registered_source(raw) {
        entry.size_bytes = registered_bytes(&key).map(|b| b.len() as u64);
        entry.found_at = Some(key);
        entry.status = RefStatus::Loaded;
        return;
    }
    let Some(found) = resolve_path(raw, base_dir) else {
        return;
    };
    record_file(entry, &found);
}

fn record_file(entry: &mut ReferenceEntry, found: &Path) {
    entry.found_at = Some(found.to_string_lossy().into_owned());
    entry.status = RefStatus::Loaded;
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(meta) = std::fs::metadata(found) {
        entry.size_bytes = Some(meta.len());
        entry.modified = meta.modified().ok();
    }
}

/// Resolve `raw` into `found_at` without statting: unloaded rows keep no
/// size/date (spec) but still know where their file lives, so previews
/// and path operations work without loading.
fn resolve_only(entry: &mut ReferenceEntry, raw: &str, base_dir: &Path) {
    if raw.is_empty() {
        return;
    }
    if let Some(found) = resolve_path(raw, base_dir) {
        entry.found_at = Some(found.to_string_lossy().into_owned());
    }
}

fn file_name_only(raw: &str) -> &str {
    raw.rsplit(['/', '\\']).next().unwrap_or(raw)
}

/// Stale propagation (plan §3.1): a Loaded parent with a Stale descendant
/// shows Stale. Roots append before their children, so one reverse pass
/// carries staleness transitively up any depth: by the time the iteration
/// reaches a parent, the parent already reflects its own subtree.
/// Unloaded/NotFound/Failed rows are never overridden.
fn propagate_stale(entries: &mut [ReferenceEntry]) {
    let index: HashMap<u64, usize> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.key, i))
        .collect();
    for rev in (0..entries.len()).rev() {
        if entries[rev].status != RefStatus::Stale {
            continue;
        }
        if let Some(pk) = entries[rev].parent_key {
            if let Some(&pi) = index.get(&pk) {
                if entries[pi].status == RefStatus::Loaded {
                    entries[pi].status = RefStatus::Stale;
                }
            }
        }
    }
}

fn collect_entries_impl(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
    prev: &std::collections::HashMap<u64, crate::io::xref_model::RefBaseline>,
    deduplicate_nested: bool,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    let listing = Listing {
        doc,
        base_dir,
        unloaded,
        prev,
    };
    let mut entries: Vec<ReferenceEntry> = Vec::new();
    let xref_owners = listing.list_drawings(&mut entries);
    listing.list_images(&xref_owners, &mut entries);
    listing.list_underlays(&xref_owners, &mut entries);
    listing.list_point_clouds(&mut entries);
    listing.list_nested(&mut entries);
    if deduplicate_nested {
        hierarchy::prune(doc, &mut entries);
    }
    propagate_stale(&mut entries);
    entries
}
