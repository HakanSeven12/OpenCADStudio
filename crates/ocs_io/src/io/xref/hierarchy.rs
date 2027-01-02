//! Identify host-table copies of references owned by other drawings.
use super::{file_name_key, graph, HashSet};
use crate::io::xref_model::{RefKind, RefStatus, ReferenceEntry};
use document::Document;
use std::path::Path;

/// The drawing references that the drawing itself places, by key: not those
/// that only the content of another reference places.
pub(super) fn placed_drawings(doc: &Document) -> HashSet<u64> {
    use document::EntityType;
    let definitions: HashSet<_> = doc
        .block_records
        .iter()
        .filter(|r| {
            r.flags.is_xref
                || r.flags.is_xref_overlay
                || r.flags.is_external
                || r.name.contains('|')
        })
        .map(|r| r.handle)
        .collect();
    let mut placed = HashSet::default();
    for entity in doc.entities() {
        if let EntityType::Insert(ins) = entity {
            if !definitions.contains(&ins.common.owner_handle) {
                if let Some(record) = doc.block_records.get(&ins.block_name) {
                    if record.flags.is_xref || record.flags.is_xref_overlay {
                        placed.insert(record.handle.value());
                    }
                }
            }
        }
    }
    placed
}

/// Owners always precede their children. Hide only the unloaded occurrence's
/// descendants, including entries several levels down the same branch.
pub(super) fn prune(doc: &Document, entries: &mut Vec<ReferenceEntry>) {
    let placed = placed_drawings(doc);

    // AutoCAD saves copies of nested definitions in the host table (#2838).
    // Only unplaced definitions are candidates. A placed copy is actionable.
    let candidate = |e: &ReferenceEntry| {
        e.kind == RefKind::DwgXref && e.parent_key.is_none() && !placed.contains(&e.key)
    };
    let mut nested = NestedDrawings::default();
    if entries.iter().any(candidate) {
        for entry in entries
            .iter()
            .filter(|e| e.kind == RefKind::DwgXref && e.parent_key.is_some())
        {
            nested.add(&entry.name, &entry.saved_path, entry.found_at.as_deref());
        }
        // A saved copy has no content of its own. Neither a missing path
        // nor an explicitly unloaded definition is evidence that we should
        // read a dormant drawing. Keep these rows available for repair.
        let probe = entries.iter().any(|e| {
            candidate(e)
                && matches!(e.status, RefStatus::Loaded | RefStatus::Stale)
                && e.found_at.is_some()
                && !nested.contains(&e.name, &e.saved_path, e.found_at.as_deref())
                && doc
                    .block_records
                    .get(&e.name)
                    .is_some_and(|r| r.entity_handles.is_empty())
        });
        nested.include_inactive(doc, entries, probe);
    }
    let mut hidden = HashSet::default();
    entries.retain(|entry| {
        let mirror = candidate(entry)
            && nested.contains(&entry.name, &entry.saved_path, entry.found_at.as_deref());
        let hide = mirror || entry.parent_key.is_some_and(|p| hidden.contains(&p));
        if hide || entry.status == RefStatus::Unloaded {
            hidden.insert(entry.key);
        }
        !hide
    });
}

#[derive(Default)]
struct NestedDrawings {
    paths: HashSet<graph::XrefResourceId>,
    names: HashSet<(String, String)>,
}

impl NestedDrawings {
    fn add(&mut self, name: &str, locator: &str, found: Option<&str>) {
        self.names
            .insert((name.to_uppercase(), file_name_key(locator)));
        if let Some(path) = found {
            self.paths.insert(graph::desktop_identity(Path::new(path)));
        }
    }

    /// A saved copy keeps the path its parent had where it was last saved,
    /// so it can resolve to another folder's file (#2838). Its block name and
    /// file name together still tell whose copy it is.
    fn contains(&self, name: &str, locator: &str, found: Option<&str>) -> bool {
        self.names
            .contains(&(name.to_uppercase(), file_name_key(locator)))
            || found.is_some_and(|path| {
                self.paths
                    .contains(&graph::desktop_identity(Path::new(path)))
            })
    }

    /// Keep a saved mirror out of the host rows even when its parent is
    /// unloaded. No child is published or attached to the open document.
    fn include_inactive(&mut self, doc: &Document, roots: &[ReferenceEntry], probe: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use super::{nested_scans, NestedScanKey};
            let mut pending = Vec::new();
            for entry in roots.iter().filter(|e| {
                e.parent_key.is_none()
                    && e.kind == RefKind::DwgXref
                    && e.status == RefStatus::Unloaded
            }) {
                let Some(path) = entry.found_at.as_deref() else {
                    continue;
                };
                let key = NestedScanKey {
                    root_key: entry.key,
                    path: path.to_owned(),
                    locator: entry.saved_path.clone(),
                    host: doc.source_path.clone(),
                };
                let cached = nested_scans()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&key);
                if let Some(scan) = cached.filter(|scan| scan.is_current()) {
                    for row in scan
                        .rows
                        .iter()
                        .filter(|r| matches!(r.kind, ocs_save::ExternalReferenceKind::Drawing))
                    {
                        self.add(&row.name, &row.locator, row.found_at.as_deref());
                    }
                } else if probe {
                    pending.push(std::path::PathBuf::from(path));
                }
            }
            let mut visited = HashSet::default();
            while let Some(path) = pending.pop() {
                if !visited.insert(graph::desktop_identity(&path)) {
                    continue;
                }
                let Some(edges) = source_edges(&path) else {
                    continue;
                };
                for edge in edges.iter().filter(|e| !e.overlay) {
                    let child =
                        super::resolve_path(&edge.locator, path.parent().unwrap_or(Path::new("")));
                    let found = child.as_ref().map(|p| p.to_string_lossy());
                    self.add(&edge.name, &edge.locator, found.as_deref());
                    if edge.placed && !edge.unloaded {
                        pending.extend(child);
                    }
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (doc, roots, probe);
    }
}

/// A DWG from another editor can have been saved with its parent already
/// unloaded and with no ownership flags on the copied block records. Read
/// each source once per file revision and retain only its authored edges.
#[cfg(not(target_arch = "wasm32"))]
fn source_edges(path: &Path) -> Option<super::Arc<Vec<graph::XrefEdge>>> {
    use super::{Arc, Mutex, OnceLock};
    use std::{path::PathBuf, time::SystemTime};
    type EdgeCache = lru::LruCache<PathBuf, ((u64, SystemTime), Arc<Vec<graph::XrefEdge>>)>;
    static CACHE: OnceLock<Mutex<EdgeCache>> = OnceLock::new();
    let stamp = super::file_stamp(path.to_str()?)?;
    const KEPT: std::num::NonZeroUsize = std::num::NonZeroUsize::MIN.saturating_add(255);
    let cache = CACHE.get_or_init(|| Mutex::new(EdgeCache::new(KEPT)));
    if let Some((old, edges)) = cache.lock().ok()?.get(path) {
        if stamp == *old {
            return Some(Arc::clone(edges));
        }
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dwg"))
    {
        return None;
    }
    let document = {
        let options = ocs_save::dwg_read_options(false, stamp.0).without_roundtrip_data();
        let snapshot = crate::io::read_drawing_snapshot(path).ok()?;
        let mut reader = document::DwgReader::from_stream_with_options(snapshot, options);
        reader
            .read_visiting(|_, entity| {
                matches!(entity, document::EntityType::Insert(_)).then_some(entity)
            })
            .ok()?
            .into()
    };
    let source = graph::ParsedXrefSource {
        document,
        path: path.to_owned(),
        context: None,
        content: None,
        unavailable: false,
    };
    let edges = Arc::new(graph::edges(&source));
    let mut cache = cache.lock().ok()?;
    cache.put(path.to_owned(), (stamp, Arc::clone(&edges)));
    Some(edges)
}
