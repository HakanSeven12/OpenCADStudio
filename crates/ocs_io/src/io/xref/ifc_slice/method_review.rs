//! Read-only inspection and one atomic, explicit overview action.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::io::xref::{self as host, XrefRead, XrefStatus};
use super::{
    continuity::{bootstrap, runtime, storage, transaction},
    reload_policy::{self, Choice},
};
use document::{Document, Handle};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct MethodReview {
    pub name: String,
    pub block: Handle,
    pub legacy_method: bool,
    pub current: Option<runtime::PendingUpgrade>,
    pub current_error: Option<String>,
    pub warnings: Vec<String>,
    pub geometry_warning: bool,
    pub known_affected_objects: Option<usize>,
    pub legacy: Option<XrefRead>,
    guard: transaction::ReloadGuard,
    path: PathBuf,
    resolved_identity: PathBuf,
    source_digest: String,
}

fn source_bytes(path: &Path) -> Result<Arc<Vec<u8>>, String> {
    #[cfg(target_arch = "wasm32")]
    {
        host::registered_bytes(&path.to_string_lossy())
            .ok_or_else(|| format!("IFC source is not registered: {}", path.display()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::read(path).map(Arc::new).map_err(|e| e.to_string())
    }
}

fn source_identity(path: &Path) -> Result<PathBuf, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        path.canonicalize().map_err(|e| e.to_string())
    }
    #[cfg(target_arch = "wasm32")]
    {
        Ok(path.to_path_buf())
    }
}

/// A review belongs to one source snapshot and guarded drawing reference.
/// No document, reload preference or association is changed here.
pub fn prepare(doc: &Document, block: Handle, base: &Path) -> Result<MethodReview, String> {
    let b = doc
        .block_records
        .iter()
        .find(|b| b.handle == block)
        .ok_or("Missing IFC reference")?;
    if !super::is_ifc(Path::new(&b.xref_path)) {
        return Err("Not an IFC reference".into());
    }
    let view = super::view_requests(doc)
        .remove(&block)
        .ok_or("Missing IFC view")??;
    reload_policy::choice(doc, block)?;
    let saved = storage::read_snapshot(doc, block)?;
    if view.token.is_none() && saved.is_some() {
        return Err("Saved IFC snapshot has no matching tracked view tag".into());
    }
    let guard = transaction::ReloadGuard::capture(doc, block)?;
    #[cfg(target_arch = "wasm32")]
    let path = host::find_registered_source(&b.xref_path)
        .map(PathBuf::from)
        .ok_or("IFC source is not registered")?;
    #[cfg(not(target_arch = "wasm32"))]
    let path = host::resolve_path(&b.xref_path, base).ok_or("IFC source file was not found")?;
    let resolved_identity = source_identity(&path)?;
    let input = bootstrap::FrozenIfcReloadInput::prepare(
        source_bytes(&path)?,
        ocs_ifc::source_basename(&path.to_string_lossy()),
    )?;
    let model = input.model();
    let quality = model.geometry_quality();
    let mut warnings = model.preparation_warnings.clone();
    let legacy_method = view.token.is_none();
    let legacy = if legacy_method {
        match super::generate(model, &path, &view) {
            Ok(out) => Some(super::read_result(Some(path.clone()), Some(Ok(out)))),
            Err(error) => {
                warnings.push(error);
                None
            }
        }
    } else {
        None
    };
    let prepared = if view.profile == bim_drawing::input::ProjectionProfile::OcsLegacyV1 {
        // Explicit fresh regeneration, never historical V1 feature recovery.
        let token = super::fresh_token()?;
        let target = view.tracked(
            bim_drawing::input::ProjectionProfile::ObjectScopedV3,
            &token,
        )?;
        runtime::initial(model, &path, &target).map(|(out, mut pending)| {
            pending.guard = Some(guard.clone());
            (out, pending)
        })
    } else {
        runtime::prepare(&input, &path, &view, doc, block)
    };
    let mut geometry_warning = quality.unlocalized || !quality.affected_step_ids.is_empty();
    let current = prepared.and_then(|(out, pending)| {
        geometry_warning |= pending.packet.view.lines.iter().any(|line| {
            matches!(
                line.eligibility,
                bim_drawing::compare::LineEligibility::Ineligible(
                    bim_drawing::compare::IneligibilityReason::UncertainSupport
                        | bim_drawing::compare::IneligibilityReason::PreparationFailure
                        | bim_drawing::compare::IneligibilityReason::IncompleteCoverage
                )
            )
        });
        for warning in out.document.notifications.iter().map(ToString::to_string) {
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
        let mut read = super::read_result(Some(path.clone()), Some(Ok(out)));
        read.ifc_reload = Some(Box::new(pending));
        runtime::review(doc, &b.name, block, &read)
    });
    let (current, current_error) = match current {
        Ok(current) => (Some(current), None),
        Err(error) => (None, Some(error)),
    };
    Ok(MethodReview {
        name: b.name.clone(),
        block,
        legacy_method,
        current,
        current_error,
        warnings,
        geometry_warning,
        known_affected_objects: (!quality.unlocalized && !quality.affected_step_ids.is_empty())
            .then_some(quality.affected_step_ids.len()),
        legacy,
        guard,
        path,
        resolved_identity,
        source_digest: input.digest().into(),
    })
}

impl MethodReview {
    pub fn is_current(&self, doc: &Document) -> bool {
        transaction::ReloadGuard::capture(doc, self.block).is_ok_and(|guard| guard == self.guard)
    }

    pub fn apply(
        &self,
        doc: &mut Document,
        current_base: &Path,
        choice: Choice,
    ) -> Result<runtime::ReloadSummary, String> {
        if transaction::ReloadGuard::capture(doc, self.block)? != self.guard {
            return Err(
                "The IFC reference or its dimensions changed. Check the source again.".into(),
            );
        }
        let raw = &doc
            .block_records
            .iter()
            .find(|b| b.handle == self.block)
            .ok_or("Missing IFC reference")?
            .xref_path;
        #[cfg(not(target_arch = "wasm32"))]
        let current_path =
            host::resolve_path(raw, current_base).ok_or("IFC source file was not found")?;
        #[cfg(target_arch = "wasm32")]
        let current_path = {
            let _ = current_base;
            PathBuf::from(host::find_registered_source(raw).ok_or("IFC source is not registered")?)
        };
        if source_identity(&current_path)? != self.resolved_identity {
            return Err(
                "The IFC source now resolves to another file. Check the source again.".into(),
            );
        }
        let digest = Sha256::digest(source_bytes(&current_path)?.as_slice())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if digest != self.source_digest {
            return Err(
                "The IFC file changed. Check the source again before applying this choice.".into(),
            );
        }
        let mut candidate = doc.clone();
        let summary = match choice {
            Choice::Current => self
                .current
                .as_ref()
                .ok_or_else(|| {
                    self.current_error
                        .clone()
                        .unwrap_or("The current drawing method is unavailable".into())
                })?
                .accept(&mut candidate)?,
            Choice::Legacy => {
                let read = self
                    .legacy
                    .as_ref()
                    .ok_or("A tracked reference cannot return to an earlier drawing method")?;
                let old: BTreeSet<_> = super::source_keys(&candidate, self.block)
                    .ok_or("Missing IFC block")?
                    .into_values()
                    .collect();
                reload_policy::set_choice(&mut candidate, self.block, Choice::Legacy)?;
                let mut infos = vec![];
                host::merge_xref_reads(
                    &mut candidate,
                    vec![(
                        self.name.clone(),
                        self.path.to_string_lossy().into(),
                        self.block,
                        read.clone(),
                    )],
                    &mut infos,
                    None,
                );
                if infos.len() != 1 || infos[0].status != XrefStatus::Loaded {
                    return Err(infos
                        .first()
                        .map(|i| i.diagnostics.join("; "))
                        .unwrap_or("IFC reload failed".into()));
                }
                let keys = super::source_keys(&candidate, self.block)
                    .ok_or("Missing regenerated IFC block")?;
                let retained = keys.values().filter(|h| old.contains(h)).count();
                runtime::ReloadSummary {
                    retained_lines: retained,
                    fresh_lines: keys.len() - retained,
                    unresolved_references: super::unresolved(&candidate, None, Some(self.block)),
                    unresolved_dimensions: super::unresolved_dimensions(
                        &candidate,
                        Some(self.block),
                    )
                    .len(),
                }
            }
        };
        reload_policy::set_choice(&mut candidate, self.block, choice)?;
        transaction::commit_candidate(doc, candidate);
        Ok(summary)
    }
}
