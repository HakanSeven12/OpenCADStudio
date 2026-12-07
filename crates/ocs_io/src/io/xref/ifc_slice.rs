use super::*;
use crate::ifc_plan::{self, PlanModel};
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

type SourceModel = OnceLock<Result<continuity::bootstrap::FrozenIfcReloadInput, String>>;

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
        self.read_mode(raw, base, view, None)
    }
    pub fn read_for_host(
        &self,
        raw: &str,
        base: &Path,
        view: &View,
        doc: &Document,
        block: Handle,
        offer_upgrade: bool,
    ) -> XrefRead {
        if !offer_upgrade && view.profile == ProjectionProfile::SharedV2 && view.token.is_none() {
            match continuity::storage::read_snapshot(doc, block) {
                Ok(None) => return self.read(raw, base, view),
                Ok(Some(_)) => return failed_read(raw, base, "Saved IFC snapshot has no matching tracked view tag"),
                Err(error) => return failed_read(raw, base, &error),
            }
        }
        self.read_mode(raw, base, view, Some((doc, block)))
    }
    fn read_mode(
        &self,
        raw: &str,
        base: &Path,
        view: &View,
        host: Option<(&Document, Handle)>,
    ) -> XrefRead {
        let mut pending = None;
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
                continuity::bootstrap::FrozenIfcReloadInput::prepare(
                    bytes,
                    ifc_plan::source_basename(&path.to_string_lossy()),
                )
            });
            let input = model.as_ref().map_err(String::clone)?;
            if let Some((doc, block)) = host {
                if view.profile != ProjectionProfile::OcsLegacyV1 || view.token.is_some() {
                    let (out, p) = continuity::runtime::prepare(input, path, view, doc, block)?;
                    pending = Some(Box::new(p));
                    return Ok(out);
                }
                if continuity::storage::read_snapshot(doc, block)?.is_some() {
                    return Err("Legacy IFC view conflicts with a saved tracked snapshot".into());
                }
            }
            generate(input.model(), path, view)
        });
        let mut read = read_result(resolved, outcome);
        read.ifc_reload = pending;
        read
    }
}

pub fn from_model(model: &PlanModel, path: &Path, view: &View) -> Result<XrefRead, String> {
    if view.token.is_some() {
        let (out, pending) = continuity::runtime::initial(model, path, view)?;
        let mut read = read_result(Some(path.to_path_buf()), Some(Ok(out)));
        read.ifc_reload = Some(Box::new(pending));
        return Ok(read);
    }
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
        ifc_reload: None,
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

pub fn fresh_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
pub fn tracked_view(
    model: &PlanModel,
    storey: usize,
    cut: f64,
    depth: f64,
) -> Result<View, String> {
    View::new(model, storey, cut, depth)?
        .tracked(ProjectionProfile::ObjectScopedV3, &fresh_token()?)
}

#[cfg(test)]
mod continuity_tests;

/// Explicit opt-out for existing untracked v2 references. Does not downgrade
/// tracked references and never fabricates a comparison baseline.
pub fn reload_v2(doc:&mut Document,base:&Path)->Vec<XrefInfo> {
    let views=view_requests(doc);
    let entries:Vec<_>=doc.block_records.iter().filter_map(|b| {
        let view=views.get(&b.handle)?.as_ref().ok()?;
        (view.profile==ProjectionProfile::SharedV2 && view.token.is_none())
            .then(||(b.name.clone(),b.xref_path.clone(),b.handle,view.clone()))
    }).collect();
    let batch=ReadBatch::default();let mut result=vec![];
    for (name,path,block,view) in entries {
        let mut read=if continuity::storage::read_snapshot(doc,block).map(|p|p.is_some()).unwrap_or(true) {
            failed_read(&path,base,"v2 view conflicts with tracked or corrupt snapshot metadata")
        } else {batch.read(&path,base,&view)};
        // Candidate-only legacy relinking keeps errors from modifying the
        // accepted source paths. Existing v2 source keys/anchor rules are used.
        let mut candidate=doc.clone();
        if matches!(read.outcome.as_ref(),Some(Ok(_))) {super::store_references_by_source(&mut candidate,block);}
        read.guard=None;
        let mut infos=vec![];super::merge_xref_reads(&mut candidate,vec![(name,path,block,read)],&mut infos,None);
        if infos.iter().any(|i|i.status==XrefStatus::Loaded) {continuity::transaction::commit_candidate(doc,candidate);}
        result.extend(infos);
    }
    result
}

/// Prepare the actual new-attachment view and read together. Unqualified
/// geometry remains usable in frozen v2 without installing an unusable tracked
/// baseline. Explicit tracked callers still fail closed.
pub fn prepare_attachment(model:&PlanModel,path:&Path,view:&View)->Result<Ready,String> {
    let mut selected=view.clone();
    let read = if selected.token.is_some() {
        if let Some((out,pending))=continuity::runtime::try_initial(model,path,&selected)? {
            let mut read=read_result(Some(path.to_path_buf()),Some(Ok(out)));
            read.ifc_reload=Some(Box::new(pending));read
        } else {
            selected.profile=ProjectionProfile::SharedV2;selected.token=None;
            let mut read=from_model(model,path,&selected)?;
            if let Some(Ok(out))=read.outcome.as_mut() {
                out.document.notifications.notify(document::notification::NotificationType::Warning,
                    "IFC geometry is usable but not qualified for tracked comparison; this reference uses frozen v2.");
            }
            read
        }
    } else {from_model(model,path,&selected)?};
    Ok(Ready{path:path.to_path_buf(),view:selected,read})
}
