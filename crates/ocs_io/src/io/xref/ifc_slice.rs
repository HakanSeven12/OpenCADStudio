use super::*;
use crate::ifc_plan::{self, PlanModel};
use bim_drawing::input::ProjectionProfile;
// The document side lives in `ocs_ifc::xref`; this module is the host's.
pub use ocs_ifc::xref::{
    ensure_app, fresh_token, generate, is_ifc, reload_policy, source_keys, tracked_view,
    unresolved, unresolved_dimensions, view_requests, views, View, METHOD_CHOICE_REQUIRED,
};

#[derive(Clone, Debug)]
pub struct Ready {
    pub path: PathBuf,
    pub view: View,
    pub read: XrefRead,
}

#[cfg(target_arch = "wasm32")]
pub fn watch_attachment(read:&mut XrefRead)->Option<continuity::storage::AttachProof>{
    let pending=read.ifc_reload.as_mut()?;
    if pending.baseline.is_some() || pending.bootstrap || pending.restore_only {return None;}
    let proof=continuity::storage::AttachProof::default();
    pending.proof=Some(proof.clone());
    Some(proof)
}

pub mod continuity;
pub mod method_review;

/// Preview one accepted saved IFC view while the normal loader verifies and
/// reconstructs the interactive reference. This never changes the document.
#[cfg(not(target_arch = "wasm32"))]
pub fn saved_open_preview(doc: &Document) -> Option<crate::io::SavedIfcPreview> {
    ReadBatch::default().preview(doc)
}

#[cfg(not(target_arch = "wasm32"))]
impl ReadBatch {
    pub fn preview(&self, doc: &Document) -> Option<crate::io::SavedIfcPreview> {
        let requests = view_requests(doc);
        let mut visible = requests.iter().filter(|(key, _)| {
            doc.block_records
                .iter()
                .any(|block| block.handle == **key && !block.flags.is_xref_unloaded)
        });
        let (&block, view) = visible.next()?;
        if visible.next().is_some() {
            return None;
        }
        let view = view.as_ref().ok()?;
        let token = view.token.as_deref()?;
        let verified = continuity::storage::verify_installation(doc, block).ok()?;
        let packet = &verified.packet;
        if packet.token != token
            || view.accepted_generation?.to_string()
                != packet.view.context.generation.semantics.revision
            || view.depth != packet.view.context.view.depth_metres
            || !(1..=32768).contains(&packet.view.lines.len())
        {
            return None;
        }
        let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for point in packet.view.lines.iter().flat_map(|line| line.ends_metres) {
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
        let size = [max[0] - min[0], max[1] - min[1]];
        let span = size[0].max(size[1]);
        if !span.is_finite() || span <= 0. {
            return None;
        }
        let offset = size.map(|side| (1. - side / span) * 0.5);
        let preview = packet
            .view
            .lines
            .iter()
            .map(|line| {
                line.ends_metres.map(|point| {
                    let x = offset[0] + (point[0] - min[0]) / span;
                    let y = offset[1] + (max[1] - point[1]) / span;
                    [x as f32, y as f32]
                })
            })
            .collect();
        *self.preview.lock().ok()? = Some(verified);
        Some(preview)
    }
}

pub(super) fn failed_read(raw: &str, base: &Path, error: &str) -> XrefRead {
    read_result(Some(base.join(raw)), Some(Err(error.to_owned())))
}

struct SourceFile {
    bytes: Arc<Vec<u8>>,
    model: OnceLock<Result<continuity::bootstrap::FrozenIfcReloadInput, String>>,
}
type SourceModel = OnceLock<Result<SourceFile, String>>;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ReadSourceKey {
    Path(PathBuf),
    BoundResource(u64),
}

/// The browser has no files: sources come from the registry.
const ON_WEB: bool = cfg!(target_arch = "wasm32");

/// Share a source snapshot across slices in one open or reload operation.
pub struct ReadBatch {
    preview: Mutex<Option<continuity::storage::InstalledSnapshot>>,
    models: Mutex<HashMap<ReadSourceKey, Arc<SourceModel>>>,
    registered: bool,
}

impl Default for ReadBatch {
    fn default() -> Self {
        Self {
            models: Mutex::default(),
            preview: Mutex::default(),
            registered: ON_WEB,
        }
    }
}

impl ReadBatch {
    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fn from_registry() -> Self {
        Self {
            models: Mutex::default(),
            preview: Mutex::default(),
            registered: true,
        }
    }

    pub fn read(&self, raw: &str, base: &Path, view: &View) -> XrefRead {
        self.read_mode(raw, base, view, None, None, false)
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
        self.read_for_host_with_source(raw, base, view, (doc, block), offer_upgrade, None)
    }

    pub fn read_bound_for_host(
        &self,
        raw: &str,
        base: &Path,
        view: &View,
        host: (&Document, Handle),
        offer_upgrade: bool,
        source: &ocs_save::ExternalSourceBytes,
    ) -> XrefRead {
        self.read_for_host_with_source(raw, base, view, host, offer_upgrade, Some(source))
    }

    fn read_for_host_with_source(
        &self,
        raw: &str,
        base: &Path,
        view: &View,
        host: (&Document, Handle),
        offer_upgrade: bool,
        source: Option<&ocs_save::ExternalSourceBytes>,
    ) -> XrefRead {
        let (doc, block) = host;
        let choice = match reload_policy::choice(doc, block) {
            Ok(choice) => choice,
            Err(error) => return failed_read(raw, base, &error),
        };
        if view.token.is_some() && choice == Some(reload_policy::Choice::Legacy) {
            return failed_read(
                raw,
                base,
                "A tracked IFC reference cannot silently return to an earlier drawing method",
            );
        }
        if offer_upgrade && view.token.is_none() {
            match choice {
                None => return failed_read(raw, base, METHOD_CHOICE_REQUIRED),
                Some(reload_policy::Choice::Legacy) => {
                    match continuity::storage::read_snapshot(doc, block) {
                        Ok(None) => return self.read_mode(raw, base, view, None, source, false),
                        Ok(Some(_)) => {
                            return failed_read(
                                raw,
                                base,
                                "Saved IFC snapshot has no matching tracked view tag",
                            )
                        }
                        Err(error) => return failed_read(raw, base, &error),
                    }
                }
                Some(reload_policy::Choice::Current) => {}
            }
        }
        if !offer_upgrade && view.profile == ProjectionProfile::SharedV2 && view.token.is_none() {
            match continuity::storage::read_snapshot(doc, block) {
                Ok(None) => return self.read_mode(raw, base, view, None, source, false),
                Ok(Some(_)) => {
                    return failed_read(
                        raw,
                        base,
                        "Saved IFC snapshot has no matching tracked view tag",
                    )
                }
                Err(error) => return failed_read(raw, base, &error),
            }
        }
        self.read_mode(raw, base, view, Some((doc, block)), source, !offer_upgrade)
    }
    fn read_mode(
        &self,
        raw: &str,
        base: &Path,
        view: &View,
        host: Option<(&Document, Handle)>,
        source: Option<&ocs_save::ExternalSourceBytes>,
        allow_restore: bool,
    ) -> XrefRead {
        let mut pending = None;
        let resolved = if source.is_some() {
            Some(base.join(raw))
        } else if self.registered {
            find_registered_source(raw).map(PathBuf::from)
        } else {
            resolve_path(raw, base)
        };
        let outcome = resolved.as_ref().map(|path| {
            let key = if let Some(source) = source {
                ReadSourceKey::BoundResource(source.resource_id)
            } else if self.registered {
                ReadSourceKey::Path(PathBuf::from(file_name_key(&path.to_string_lossy())))
            } else {
                ReadSourceKey::Path(path.canonicalize().unwrap_or_else(|_| path.clone()))
            };
            let slot = self
                .models
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(key)
                .or_default()
                .clone();
            let source = slot.get_or_init(|| {
                let bytes = if let Some(source) = source {
                    Arc::clone(&source.bytes)
                } else if self.registered {
                    registered_bytes(&path.to_string_lossy()).ok_or_else(|| {
                        format!("IFC source is no longer registered: {}", path.display())
                    })?
                } else {
                    Arc::new(std::fs::read(path).map_err(|error| error.to_string())?)
                };
                Ok(SourceFile {
                    bytes,
                    model: OnceLock::new(),
                })
            });
            let source = source.as_ref().map_err(String::clone)?;
            if allow_restore {
                if let Some((doc, block)) = host {
                    if let Some((out, staged)) = continuity::runtime::restore_saved(
                        &source.bytes,
                        path,
                        view,
                        doc,
                        block,
                        self.preview.lock().ok().and_then(|mut slot| {
                            if slot.as_ref()?.key == block {
                                slot.take()
                            } else {
                                None
                            }
                        }),
                    ) {
                        pending = Some(Box::new(staged));
                        return Ok(out);
                    }
                }
            }
            let model = source.model.get_or_init(|| {
                continuity::bootstrap::FrozenIfcReloadInput::prepare(
                    source.bytes.clone(),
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
        read.resource_id = source.map(|source| source.resource_id);
        read
    }
}

pub fn from_model(model: &PlanModel, path: &Path, view: &View) -> Result<XrefRead, String> {
    if view.token.is_some() {
        return tracked_read(model, path, view, None);
    }
    Ok(read_result(
        Some(path.to_path_buf()),
        Some(Ok(generate(model, path, view)?)),
    ))
}

fn tracked_read(
    model: &PlanModel,
    path: &Path,
    view: &View,
    preview: Option<std::sync::Arc<ifc_plan::preview::Full>>,
) -> Result<XrefRead, String> {
    let (out, pending) = continuity::runtime::initial_with_preview(model, path, view, preview)?;
    let mut read = read_result(Some(path.to_path_buf()), Some(Ok(out)));
    read.ifc_reload = Some(Box::new(pending));
    Ok(read)
}

pub fn prepare_preview_attachment(
    model: &PlanModel,
    path: &Path,
    view: &View,
    preview: std::sync::Arc<ifc_plan::preview::Full>,
) -> Result<Ready, String> {
    Ok(Ready {
        path: path.to_path_buf(),
        view: view.clone(),
        read: tracked_read(model, path, view, Some(preview))?,
    })
}

fn read_result(
    resolved: Option<PathBuf>,
    outcome: Option<Result<document::ReadOutcome, String>>,
) -> XrefRead {
    XrefRead {
        root_stamp: None,
        resolved,
        outcome,
        source_sha256: None,
        content: None,
        context: None,
        resource_id: None,
        nested_rows: Vec::new(),
        graph_diagnostics: Vec::new(),
        session_hidden: Default::default(),
        guard: None,
        circular_root: false,
        ifc_reload: None,
    }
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

#[cfg(test)]
mod continuity_tests;

/// Explicit opt-out for existing untracked v2 references. Does not downgrade
/// tracked references and never fabricates a comparison baseline.
pub fn reload_v2(doc: &mut Document, base: &Path) -> Vec<XrefInfo> {
    let views = view_requests(doc);
    let entries: Vec<_> = doc
        .block_records
        .iter()
        .filter_map(|b| {
            let view = views.get(&b.handle)?.as_ref().ok()?;
            (view.profile == ProjectionProfile::SharedV2 && view.token.is_none())
                .then(|| (b.name.clone(), b.xref_path.clone(), b.handle, view.clone()))
        })
        .collect();
    let batch = ReadBatch::default();
    let mut result = vec![];
    for (name, path, block, view) in entries {
        let mut read = if continuity::storage::read_snapshot(doc, block)
            .map(|p| p.is_some())
            .unwrap_or(true)
        {
            failed_read(
                &path,
                base,
                "v2 view conflicts with tracked or corrupt snapshot metadata",
            )
        } else {
            batch.read_for_host(&path, base, &view, doc, block, true)
        };
        // Candidate-only legacy relinking keeps errors from modifying the
        // accepted source paths. Existing v2 source keys/anchor rules are used.
        let mut candidate = doc.clone();
        if matches!(read.outcome.as_ref(), Some(Ok(_))) {
            super::store_references_by_source(&mut candidate, block);
        }
        read.guard = None;
        let mut infos = vec![];
        super::merge_xref_reads(
            &mut candidate,
            vec![(name, path, block, read)],
            &mut infos,
            None,
        );
        if infos.iter().any(|i| i.status == XrefStatus::Loaded) {
            continuity::transaction::commit_candidate(doc, candidate);
        }
        result.extend(infos);
    }
    result
}

/// Keep the explicitly selected attachment method. Usable tracked geometry
/// retains its actual qualification; warnings never silently select frozen v2.
pub fn prepare_attachment(model: &PlanModel, path: &Path, view: &View) -> Result<Ready, String> {
    Ok(Ready {
        path: path.to_path_buf(),
        view: view.clone(),
        read: from_model(model, path, view)?,
    })
}
