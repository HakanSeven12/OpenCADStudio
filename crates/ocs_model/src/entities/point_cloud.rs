//! The point cloud definition an entity names, and the files it points at.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use document::Document;
use document::entities::PointCloudExData;
use document::objects::{ClassObjectData, ObjectType, PointCloudDefinition};
use rustc_hash::FxHashMap;

/// The point cloud definition a PointCloudEx names.
pub fn definition<'a>(
    document: &'a Document,
    data: &PointCloudExData,
) -> Option<&'a PointCloudDefinition> {
    match document.objects.get(&data.definition_handle)? {
        ObjectType::ClassObject(object) => match &object.data {
            ClassObjectData::PointCloudDefinitionEx(definition)
            | ClassObjectData::PointCloudDefinition(definition) => Some(definition),
            _ => None,
        },
        _ => None,
    }
}

/// Which open drawing a scan was found for: two drawings can store the same path
/// and mean two files. It is the file of the drawing and its id: new drawings
/// have no file, or all that of the template they were started from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OfDrawing {
    file: String,
    id: String,
}

impl OfDrawing {
    pub fn of(document: &Document) -> Self {
        Self { file: document.source_path.clone().unwrap_or_default(), id: document.header.fingerprint_guid.clone() }
    }

    /// Where the path `stored` was found for the drawing, which may have got its
    /// id since.
    fn found(&self, map: &FxHashMap<(Self, String), PathBuf>, stored: &str) -> Option<PathBuf> {
        let without_id = || Self { file: self.file.clone(), id: String::new() };
        let of = |drawing: Self| map.get(&(drawing, stored.to_string())).cloned();
        of(self.clone()).or_else(|| of(without_id()).filter(|_| !self.file.is_empty()))
    }
}

type Sources = Mutex<FxHashMap<(OfDrawing, String), PathBuf>>;

fn sources() -> &'static Sources {
    static SOURCES: OnceLock<Sources> = OnceLock::new();
    SOURCES.get_or_init(Default::default)
}

/// The scan file a PointCloudEx shows, when it exists: the stored path as
/// is, else where it was found for this drawing, else relative to the folder of
/// the drawing. A drawing without a file has the working folder for one.
pub fn resolve_source(document: &Document, data: &PointCloudExData) -> Option<PathBuf> {
    // An unloaded cloud draws as a missing one: its box and saved path.
    if definition(document, data).is_some_and(|def| !def.is_loaded) {
        return None;
    }
    let stored = definition(document, data)?.source_filename.trim();
    if stored.is_empty() {
        return None;
    }
    let path = PathBuf::from(stored.replace('\\', "/"));
    let allowed = crate::servers::allowed(stored);
    if allowed && path.is_absolute() && path.is_file() {
        return Some(path);
    }
    if let Some(found) = sources()
        .lock()
        .ok()
        .and_then(|map| OfDrawing::of(document).found(&map, stored))
    {
        if found.is_file() {
            return Some(found);
        }
    }
    let folder = document.source_path.as_deref().and_then(|file| Path::new(file).parent());
    let path = folder.map_or_else(|| path.clone(), |folder| folder.join(&path));
    (allowed && path.is_file()).then_some(path)
}

/// Where a stored (relative or moved) scan path of a drawing was found; the
/// definition names the stored path.
pub fn register_source(drawing: &OfDrawing, stored: &str, resolved: PathBuf) {
    if let Ok(mut map) = sources().lock() {
        map.insert((drawing.clone(), stored.trim().to_string()), resolved);
    }
}

/// The drawing was `before` and has another file now: its scans stay where they
/// were found.
pub fn keep_sources(before: &OfDrawing, document: &Document) {
    let now = OfDrawing::of(document);
    let Ok(mut map) = sources().lock() else { return };
    for object in document.objects.values() {
        let ObjectType::ClassObject(object) = object else { continue };
        let (ClassObjectData::PointCloudDefinitionEx(definition) | ClassObjectData::PointCloudDefinition(definition)) = &object.data else { continue };
        let stored = definition.source_filename.trim().to_string();
        if let Some(found) = before.found(&map, &stored) {
            map.insert((now.clone(), stored), found);
        }
    }
}
