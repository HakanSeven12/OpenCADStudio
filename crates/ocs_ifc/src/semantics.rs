//! IFC facts that are not geometry (#4839): storeys, spaces with their areas
//! and numbers, elements with requested property set values, space
//! boundaries and the openings of a host with their doors and windows. Read
//! by open-bim-drawing's `read_semantics`, without the tessellator.
//!
//! One index is kept per source file and reused across storey and view
//! changes. It is read again when the file changes (its size or modification
//! time) or when a query asks for a property the index was not read with.
use bim_drawing::output::PersistentId;
pub use bim_drawing_ifc::semantics::*;
use bim_drawing_ifc::IfcSourceDescriptor;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// A property set value asked for by name: `(set, property)`.
pub type PropertyName = (String, String);

struct Cached {
    stamp: (u64, Option<SystemTime>),
    properties: BTreeSet<PropertyName>,
    index: Arc<SemanticIndex>,
}

static CACHE: Mutex<Option<HashMap<PathBuf, Cached>>> = Mutex::new(None);

/// The semantic index of the IFC file at `path`, holding at least the
/// `properties` asked for. The same `Arc` comes back while the file is
/// unchanged, so callers can query it across storeys and views.
pub fn index(path: &Path, properties: &BTreeSet<PropertyName>) -> Result<Arc<SemanticIndex>, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let stamp = (meta.len(), meta.modified().ok());
    let mut cache = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let cache = cache.get_or_insert_with(HashMap::new);
    let mut wanted = properties.clone();
    if let Some(hit) = cache.get(path).filter(|hit| hit.stamp == stamp) {
        if properties.is_subset(&hit.properties) {
            return Ok(hit.index.clone());
        }
        // Keep what earlier queries asked for, so alternating queries don't
        // read the file each time.
        wanted.extend(hit.properties.iter().cloned());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let index = Arc::new(read(&bytes, crate::source_basename(&path.to_string_lossy()), &wanted)?);
    cache.insert(
        path.to_path_buf(),
        Cached {
            stamp,
            properties: wanted,
            index: index.clone(),
        },
    );
    Ok(index)
}

/// Read the facts of one IFC source, with space boundaries and openings and
/// the given property set values.
pub fn read(bytes: &[u8], label: &str, properties: &BTreeSet<PropertyName>) -> Result<SemanticIndex, String> {
    let label = if label.is_empty() { "ocs-ifc-input" } else { label };
    let source = IfcSourceDescriptor {
        identity: PersistentId {
            scheme: "ocs.ifc.input".into(),
            value: label.into(),
        },
        coordinate_system: PersistentId {
            scheme: "ocs.ifc.frame".into(),
            value: label.into(),
        },
    };
    let request = properties
        .iter()
        .fold(SemanticRequest::default().with_relationships(), |request, (set, name)| {
            request.with_property(set, name)
        });
    read_semantics(bytes, &source, &request).map_err(|e| format!("{}: {}", e.code, e.message))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn the_index_is_reused_until_the_file_or_the_request_changes() {
        let dir = std::env::temp_dir().join(format!("ocs-ifc-semantics-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("two-walls.ifc");
        std::fs::write(&path, crate::TWO_WALLS_FIXTURE).unwrap();
        let none = BTreeSet::new();
        let first = index(&path, &none).unwrap();
        assert!(Arc::ptr_eq(&first, &index(&path, &none).unwrap()));
        assert!(!first.elements(StoreyScope::All).unwrap().is_empty());
        let wall = (String::from("Pset_WallCommon"), String::from("IsExternal"));
        let with_wall = index(&path, &BTreeSet::from([wall.clone()])).unwrap();
        assert!(!Arc::ptr_eq(&first, &with_wall));
        // The property stays in the index for a query that no longer asks.
        assert!(Arc::ptr_eq(&with_wall, &index(&path, &none).unwrap()));
        let key = &with_wall.elements(StoreyScope::All).unwrap()[0].identity.key;
        assert!(with_wall.property(key, &wall.0, &wall.1).is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }
}
