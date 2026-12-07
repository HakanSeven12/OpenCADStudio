use super::*;
use crate::ifc_plan::{self, PlanModel};
#[cfg(test)]
use bim_drawing::input::ProjectionProfile;
use document::{
    objects::{AssociativeData, ObjectType},
    tables::AppId,
    xdata::XDataValue,
};

const VIEW_APP: &str = "OPENAEC_IFC_XREF";
const LINE_KEY_PREFIX: &str = "xref-key=";

#[derive(Clone, Debug)]
pub struct Ready {
    pub path: PathBuf,
    pub view: View,
    pub read: XrefRead,
}

mod view;
pub use view::View;
pub mod continuity;
mod legacy;

pub fn is_ifc(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ifc"))
}

pub fn ensure_app(doc: &mut Document) {
    register_app(doc, VIEW_APP);
}

fn register_app(doc: &mut Document, name: &str) {
    if doc.app_ids.get(name).is_none() {
        let mut app = AppId::new(name);
        app.handle = doc.allocate_handle();
        let _ = doc.app_ids.add(app);
    }
}

/// Every IFC block is dispatched explicitly, including invalid or missing view metadata.
pub fn view_requests(doc: &Document) -> HashMap<Handle, Result<View, String>> {
    let mut requests: HashMap<_, _> = doc
        .block_records
        .iter()
        .filter(|b| (b.flags.is_xref || b.flags.is_xref_overlay) && is_ifc(Path::new(&b.xref_path)))
        .map(|b| {
            (
                b.handle,
                Err("Missing IFC projection profile metadata.".into()),
            )
        })
        .collect();
    let mut seen = HashSet::default();
    for entity in doc.entities() {
        let EntityType::Insert(insert) = entity else {
            continue;
        };
        let Some(block) = doc.block_records.get(&insert.block_name) else {
            continue;
        };
        let Some(request) = requests.get_mut(&block.handle) else {
            continue;
        };
        let next = View::from_insert(insert)
            .ok_or_else(|| "Unsupported or invalid IFC projection profile metadata.".to_owned());
        if seen.insert(block.handle) {
            *request = next;
        } else if request.is_ok() && next.as_ref().ok() != request.as_ref().ok() {
            *request =
                Err("Conflicting IFC projection profile metadata for the same reference.".into());
        }
    }
    requests
}

pub fn views(doc: &Document) -> HashMap<Handle, View> {
    view_requests(doc)
        .into_iter()
        .filter_map(|(id, view)| view.ok().map(|v| (id, v)))
        .collect()
}

pub(super) fn failed_read(raw: &str, base: &Path, error: &str) -> XrefRead {
    read_result(Some(base.join(raw)), Some(Err(error.to_owned())))
}

type SourceModel = OnceLock<Result<PlanModel, String>>;

/// Share a source snapshot across slices in one open or reload operation.
pub struct ReadBatch {
    models: Mutex<HashMap<PathBuf, Arc<SourceModel>>>,
    registered: bool,
}

impl Default for ReadBatch {
    fn default() -> Self {
        Self {
            models: Mutex::default(),
            registered: cfg!(target_arch = "wasm32"),
        }
    }
}

impl ReadBatch {
    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fn from_registry() -> Self {
        Self {
            models: Mutex::default(),
            registered: true,
        }
    }

    pub fn read(&self, raw: &str, base: &Path, view: &View) -> XrefRead {
        let resolved = if self.registered {
            find_registered_source(raw).map(PathBuf::from)
        } else {
            resolve_path(raw, base)
        };
        let outcome = resolved.as_ref().map(|path| {
            let key = if self.registered {
                PathBuf::from(file_name_key(&path.to_string_lossy()))
            } else {
                path.canonicalize().unwrap_or_else(|_| path.clone())
            };
            let slot = self.models.lock().unwrap().entry(key).or_default().clone();
            let model = slot.get_or_init(|| {
                let bytes = if self.registered {
                    registered_bytes(&path.to_string_lossy()).ok_or_else(|| {
                        format!("IFC source is no longer registered: {}", path.display())
                    })?
                } else {
                    Arc::new(std::fs::read(path).map_err(|error| error.to_string())?)
                };
                ifc_plan::load_model_for_source(
                    &bytes,
                    ifc_plan::source_basename(&path.to_string_lossy()),
                )
            });
            generate(model.as_ref().map_err(String::clone)?, path, view)
        });
        read_result(resolved, outcome)
    }
}

pub fn from_model(model: &PlanModel, path: &Path, view: &View) -> Result<XrefRead, String> {
    Ok(read_result(
        Some(path.to_path_buf()),
        Some(Ok(generate(model, path, view)?)),
    ))
}

fn read_result(
    resolved: Option<PathBuf>,
    outcome: Option<Result<document::ReadOutcome, String>>,
) -> XrefRead {
    XrefRead {
        resolved,
        outcome,
        source_sha256: None,
        content: None,
        context: None,
        resource_id: None,
        nested_rows: Vec::new(),
        graph_diagnostics: Vec::new(),
        guard: None,
        circular_root: false,
    }
}

fn generate(model: &PlanModel, path: &Path, view: &View) -> Result<document::ReadOutcome, String> {
    // The frozen route must never silently discard tracked metadata. The
    // snapshot-aware reload path handles it separately before this function.
    if view.token.is_some() {
        return Err("Tracked IFC XREF requires validated snapshot reconciliation".into());
    }
    legacy::generate(
        model,
        path,
        &legacy::LegacyRecipe {
            project: view.project.clone(),
            storey: view.storey.clone(),
            cut: view.cut,
            absolute_cut: view.elevation(model)?,
            depth: view.depth,
            profile: view.profile,
        },
    )
}

pub fn source_keys(doc: &Document, block: Handle) -> Option<HashMap<Handle, Handle>> {
    doc.block_records
        .iter()
        .find(|br| br.handle == block && is_ifc(Path::new(&br.xref_path)))?;
    Some(
        doc.entities()
            .filter(|e| e.common().owner_handle == block)
            .filter_map(|e| {
                let common = e.common();
                let data = common
                    .extended_data
                    .get_record(ifc_plan::source::APPLICATION)?;
                let key = data.values.iter().find_map(|value| match value {
                    XDataValue::String(value) => value.strip_prefix(LINE_KEY_PREFIX),
                    _ => None,
                })?;
                Some((
                    common.handle,
                    Handle::new(u64::from_str_radix(key, 16).ok()?),
                ))
            })
            .collect(),
    )
}

/// The references of `dimension` (or of every dimension) that point into an
/// IFC XREF (of `block`, or of any) by a path: the ones reported unresolved.
pub fn unresolved(doc: &Document, dimension: Option<Handle>, block: Option<Handle>) -> usize {
    // Only a reference that names a path into an XREF can count, and most
    // dimensions have none: find those first, so the Properties panel does
    // not walk every entity of the drawing for each selected dimension
    // (#3231).
    let into_xrefs: Vec<_> = doc
        .objects
        .values()
        .filter_map(|object| {
            let ObjectType::Associative(object) = object else {
                return None;
            };
            let AssociativeData::DimensionAssociation(assoc) = &object.data else {
                return None;
            };
            dimension
                .is_none_or(|id| id == assoc.dimension)
                .then_some(assoc)
        })
        .flat_map(|assoc| assoc.references.iter().flatten())
        .filter(|reference| {
            !reference.xref_paths.is_empty() || !reference.intersection_xref_paths.is_empty()
        })
        .collect();
    if into_xrefs.is_empty() {
        return 0;
    }
    let ifc_inserts: HashSet<_> = doc
        .entities()
        .filter_map(|entity| {
            let EntityType::Insert(insert) = entity else {
                return None;
            };
            let br = doc.block_records.get(&insert.block_name)?;
            (block.is_none_or(|handle| handle == br.handle)
                && is_ifc(Path::new(&br.xref_path))
                && View::from_insert(insert).is_some())
            .then_some(insert.common.handle)
        })
        .collect();
    into_xrefs
        .into_iter()
        .filter(|reference| {
            (!reference.xref_paths.is_empty()
                && reference
                    .xrefs
                    .last()
                    .is_some_and(|id| ifc_inserts.contains(id)))
                || (!reference.intersection_xref_paths.is_empty()
                    && reference
                        .intersection_objects
                        .last()
                        .is_some_and(|id| ifc_inserts.contains(id)))
        })
        .count()
}

pub(super) fn warn_unresolved(
    doc: &Document,
    updated: &[(String, Handle)],
    infos: &mut [XrefInfo],
) {
    for (name, block) in updated {
        let count = unresolved(doc, None, Some(*block));
        if let Some(info) = infos
            .iter_mut()
            .find(|info| info.name == *name && matches!(info.status, XrefStatus::Loaded))
        {
            if count != 0 {
                info.diagnostics.push(format!("{count} IFC XREF dimension reference(s) unresolved. Displayed values may be stale. Use DIMREASSOCIATE to repair."));
            }
        }
    }
}

#[cfg(test)]
mod compatibility_tests;
