//! Actual host integration. Pending work belongs to its drawing, never a
//! process-global handle map. Preview acceptance rechecks the frozen guard.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    anchors, reconcile,
    staging::{retire_keys, validate_loaded_copies, validate_source},
    storage, transaction,
    wire::SavedIfcXrefSnapshotV1,
};
pub use super::staging::{initial, initial_with_preview, prepare, restore_saved, PendingReload};
use crate::io::xref::{self as host, XrefRead};
use bim_drawing::{
    compare::{AssociationComparison, ComparisonLineIndex, PointOutcome, PointQuery},
};
use document::{
    objects::{AssociativeData, ObjectType},
    types::{Transform, Vector3},
    Document, EntityType, Handle,
};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct ReloadSummary {
    pub retained_lines: usize,
    pub fresh_lines: usize,
    pub unresolved_references: usize,
    pub unresolved_dimensions: usize,
}
#[derive(Clone, Debug)]
pub struct PendingUpgrade {
    pub new_unresolved_dimensions: usize,
    pub new_unresolved_references: usize,
    pub partial_projection: bool,
    pub name: String,
    pub block: Handle,
    pub path: String,
    pub summary: ReloadSummary,
    read: Box<XrefRead>,
}
impl PendingUpgrade {
    pub fn accept(&self, doc: &mut Document) -> Result<ReloadSummary, String> {
        match apply(
            doc,
            &self.name,
            self.block,
            &self.read,
            ApplyMode::ChooseMethod,
        )? {
            Applied::Committed(s) => Ok(s),
            Applied::Preview(_) => Err("IFC upgrade was not accepted".into()),
        }
    }
}
pub enum Applied {
    Committed(ReloadSummary),
    Preview(PendingUpgrade),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    Materialize,
    Reload,
    ChooseMethod,
}

/// Compute an overview result on a disposable clone, without changing the host.
pub fn review(
    doc: &Document,
    name: &str,
    block: Handle,
    read: &XrefRead,
) -> Result<PendingUpgrade, String> {
    let mut candidate = doc.clone();
    let summary = match apply(&mut candidate, name, block, read, ApplyMode::ChooseMethod)? {
        Applied::Committed(summary) => summary,
        Applied::Preview(_) => return Err("Unexpected IFC review state".into()),
    };
    let path = doc
        .block_records
        .iter()
        .find(|b| b.handle == block)
        .ok_or("Missing IFC block")?
        .xref_path
        .clone();
    let before = ocs_ifc::xref::unresolved_slots(doc, None, Some(block));
    let after = ocs_ifc::xref::unresolved_slots(&candidate, None, Some(block));
    let additional: Vec<_> = after.difference(&before).copied().collect();
    let before_dimensions: BTreeSet<_> = before.iter().map(|(h, _)| *h).collect();
    let additional_dimensions: BTreeSet<_> = additional
        .iter()
        .map(|(h, _)| *h)
        .filter(|h| {
            !before_dimensions.contains(h)
                && matches!(candidate.get_entity(*h), Some(EntityType::Dimension(_)))
        })
        .collect();
    Ok(PendingUpgrade {
        new_unresolved_dimensions: additional_dimensions.len(),
        new_unresolved_references: additional.len(),
        partial_projection: read.ifc_reload.as_ref().is_some_and(|pending| {
            pending.packet.view.completion == bim_drawing::output::Completion::Partial
        }),
        name: name.into(),
        block,
        path,
        summary,
        read: Box::new(read.clone()),
    })
}

fn chain_transform(doc: &Document, chain: &[Handle]) -> Option<Transform> {
    let mut transform = Transform::identity();
    let mut seen = BTreeSet::new();
    let mut owner = None;
    for (i, h) in chain.iter().enumerate() {
        let e = doc.get_entity(*h)?;
        if i == 0 && matches!(e, EntityType::Viewport(_)) {
            owner = Some(doc.block_records.get("*Model_Space")?.handle);
            continue;
        }
        let EntityType::Insert(insert) = e else {
            return None;
        };
        if !seen.insert(*h)
            || seen.len() > 8
            || insert.row_count > 1
            || insert.column_count > 1
            || owner.is_some_and(|o| insert.common.owner_handle != o)
            || insert
                .common
                .extended_data
                .get_record("AcAnnotativeData")
                .is_some()
        {
            return None;
        }
        transform = transform.compose(&crate::entities::block_ref::insert_transform(doc, insert));
        owner = Some(doc.block_records.get(&insert.block_name)?.handle);
    }
    let m = &transform.matrix.m;
    let matrix =
        glam::DMat4::from_cols_array_2d(&std::array::from_fn(|c| std::array::from_fn(|r| m[r][c])));
    (matrix.is_finite() && matrix.determinant().abs() >= 1e-18).then_some(transform)
}
fn local_hint(doc: &Document, chain: &[Handle], hint: Vector3) -> Option<[f64; 2]> {
    let transform = chain_transform(doc, chain)?;
    let m = &transform.matrix.m;
    let matrix =
        glam::DMat4::from_cols_array_2d(&std::array::from_fn(|c| std::array::from_fn(|r| m[r][c])));
    if !matrix.is_finite() || matrix.determinant().abs() < 1e-18 {
        return None;
    }
    let p = matrix
        .inverse()
        .transform_point3(glam::DVec3::new(hint.x, hint.y, hint.z));
    (p.is_finite() && p.z.abs() <= 0.001).then_some([p.x, p.y])
}

/// The CAD reference is already separated into its INSERT chain and old
/// source key. Whole-stroke matches keep their existing native snap field
/// handling. Resolve only the points that otherwise lose their source line.
fn remap_retired_anchors(
    doc: &mut Document,
    block: Handle,
    previous: &SavedIfcXrefSnapshotV1,
    current: &SavedIfcXrefSnapshotV1,
) {
    if previous.view.context.generation.semantics.revision != "4"
        || current.view.context.generation.semantics.revision != "4"
    {
        return;
    }
    let baseline = reconcile::visibility_bias_baseline(&previous.view, &current.view);
    let policy = reconcile::policy();
    let Ok(mut comparison) = AssociationComparison::new(
        baseline.as_ref().unwrap_or(&previous.view),
        &current.view,
        previous.features.as_ref(),
        current.features.as_ref(),
        &policy,
    ) else {
        return;
    };
    let old: HashMap<_, _> = previous
        .source_handles
        .iter()
        .enumerate()
        .map(|(i, h)| (h.value(), i))
        .collect();
    let current_keys: HashSet<_> = current.source_handles.iter().map(|h| h.value()).collect();
    let inserts = host::xref_inserts(doc, block);
    let mut changes = Vec::new();
    for (handle, object) in &doc.objects {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(association) = &object.data else {
            continue;
        };
        for (slot, references) in association.references.iter().enumerate() {
            for (index, reference) in references.iter().enumerate() {
                let [path] = reference.xref_paths.as_slice() else {
                    continue;
                };
                if !reference.xrefs.last().is_some_and(|h| inserts.contains(h)) {
                    continue;
                }
                let Ok(key) = u64::from_str_radix(path.trim(), 16) else {
                    continue;
                };
                if current_keys.contains(&key) {
                    continue;
                }
                let Some(&line) = old.get(&key) else { continue };
                let Some((snap, point)) =
                    anchors::point_query(reference, previous.view.lines[line].ends_metres)
                else {
                    continue;
                };
                let Some(transform) = chain_transform(doc, &reference.xrefs) else {
                    continue;
                };
                let query = PointQuery {
                    previous_result_id: previous.view.result_id.clone(),
                    previous_line: ComparisonLineIndex(line),
                    point_metres: point,
                    snap,
                };
                let Ok(PointOutcome::Resolved {
                    point_metres,
                    current_line,
                    ..
                }) = comparison.resolve_point(&query)
                else {
                    continue;
                };
                let mut reference = reference.clone();
                let Some([x, y]) = anchors::encode_point(
                    &mut reference,
                    snap,
                    current.view.lines[current_line.0].ends_metres,
                    point_metres,
                    policy.endpoint_tolerance_metres,
                ) else {
                    continue;
                };
                let m = &transform.matrix.m;
                let matrix = glam::DMat4::from_cols_array_2d(&std::array::from_fn(|c| {
                    std::array::from_fn(|r| m[r][c])
                }));
                let hint = matrix.transform_point3(glam::DVec3::new(x * 1000., y * 1000., 0.));
                if hint.is_finite() {
                    reference.osnap_point = Vector3::new(hint.x, hint.y, hint.z);
                    reference.xref_paths[0] =
                        format!("{:X}", current.source_handles[current_line.0].value());
                    changes.push((*handle, slot, index, reference));
                }
            }
        }
    }
    for (handle, slot, index, reference) in changes {
        if let Some(ObjectType::Associative(object)) = doc.objects.get_mut(&handle) {
            if let AssociativeData::DimensionAssociation(association) = &mut object.data {
                association.references[slot][index] = reference;
            }
        }
    }
}

// Bootstrap cannot infer historical endpoint order from today's v2 generator.
// Validate the stored owning-space snap point, and correct the marker only
// when one endpoint (or the midpoint) is uniquely certified by that point.
fn qualify_bootstrap(
    doc: &mut Document,
    block: Handle,
    baseline: &SavedIfcXrefSnapshotV1,
) -> BTreeSet<u64> {
    let inserts: HashSet<_> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Insert(i)
                if doc
                    .block_records
                    .get(&i.block_name)
                    .is_some_and(|b| b.handle == block) =>
            {
                Some(i.common.handle)
            }
            _ => None,
        })
        .collect();
    let lines: HashMap<_, _> = baseline
        .source_handles
        .iter()
        .zip(&baseline.view.lines)
        .map(|(h, l)| (h.value(), l.ends_metres.map(|p| p.map(|n| n * 1000.))))
        .collect();
    let mut changes = vec![];
    let mut reject = BTreeSet::new();
    for (handle, o) in &doc.objects {
        let ObjectType::Associative(o) = o else {
            continue;
        };
        let AssociativeData::DimensionAssociation(a) = &o.data else {
            continue;
        };
        for (slot, refs) in a.references.iter().enumerate() {
            for (index, r) in refs.iter().enumerate() {
                if !anchors::supported(r)
                    || r.xref_paths.len() != 1
                    || !r.xrefs.last().is_some_and(|h| inserts.contains(h))
                {
                    continue;
                }
                let Ok(key) = u64::from_str_radix(r.xref_paths[0].trim(), 16) else {
                    continue;
                };
                let Some(ends) = lines.get(&key) else {
                    continue;
                };
                let point = local_hint(doc, &r.xrefs, r.osnap_point);
                let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) <= 0.001;
                let endpoint = point.and_then(|p| {
                    if r.osnap_type == 2 {
                        near(
                            p,
                            [
                                (ends[0][0] + ends[1][0]) * 0.5,
                                (ends[0][1] + ends[1][1]) * 0.5,
                            ],
                        )
                        .then_some(2)
                    } else {
                        match (near(p, ends[0]), near(p, ends[1])) {
                            (true, false) => Some(0),
                            (false, true) => Some(1),
                            _ => None,
                        }
                    }
                });
                if let Some(end) = endpoint {
                    changes.push((*handle, slot, index, end));
                } else {
                    reject.insert(key);
                }
            }
        }
    }
    for (h, s, i, end) in changes {
        if let Some(ObjectType::Associative(o)) = doc.objects.get_mut(&h) {
            if let AssociativeData::DimensionAssociation(a) = &mut o.data {
                let r = &mut a.references[s][i];
                if end < 2 {
                    if r.main_subent_type == 2 {
                        r.osnap_distance = f64::from(end);
                    } else {
                        r.main_gs_marker = end;
                    }
                }
            }
        }
    }
    reject
}

/// The projection that was read, when it may replace what the reference shows.
fn usable_projection<'a>(
    doc: &Document,
    block: Handle,
    read: &'a XrefRead,
    pending: &PendingReload,
    mode: ApplyMode,
) -> Result<&'a document::ReadOutcome, String> {
    use bim_drawing::output::Completion;
    // A saved partial view can be rematerialized only if staging proved the
    // same source and every accepted stroke and source key are identical.
    let restoring = pending.baseline.as_ref().is_some_and(|previous| {
        previous.view.completion == Completion::Partial
            && previous.source_digest == pending.packet.source_digest
            && previous.source_handles == pending.packet.source_handles
    });
    // Opening a drawing may restore its accepted result. An explicit reload
    // can publish revised, usable linework, even with localized warnings.
    if mode == ApplyMode::Materialize
        && pending.packet.view.completion == Completion::Partial
        && !restoring
        && (pending.guard.is_some()
            || pending.baseline.is_some()
            || storage::read_snapshot(doc, block)?.is_some()
            || super::super::source_keys(doc, block).is_some_and(|keys| !keys.is_empty()))
    {
        return Err("Cannot replace an accepted IFC XREF with an incomplete projection".into());
    }
    let out = read
        .outcome
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .ok_or("IFC projection failed")?;
    if pending.packet.view.lines.is_empty() {
        return Err("No lines at this cut height or within the view depth. The accepted reference is unchanged.".into());
    }
    if out.stats.recovered()
        || !out.stats.stream_completed
        || out.stats.skipped_source_records != 0
        || out
            .document
            .notifications
            .iter()
            .any(|n| n.notification_type == document::notification::NotificationType::Error)
    {
        return Err("Incomplete IFC projection cannot replace accepted state".into());
    }
    Ok(out)
}

/// The placements of the block `name`.
fn inserts_of(doc: &Document, name: &str) -> HashSet<Handle> {
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case(name) => {
                Some(i.common.handle)
            }
            _ => None,
        })
        .collect()
}

/// The source keys that the drawing has ever used for this reference: those of
/// its lines, and those that its dimensions name.
fn historical_keys(doc: &Document, name: &str, block: Handle) -> BTreeSet<u64> {
    let mut historical = BTreeSet::new();
    if let Some(keys) = super::super::source_keys(doc, block) {
        historical.extend(keys.into_values().map(|h| h.value()));
    }
    let inserts = inserts_of(doc, name);
    for object in doc.objects.values() {
        let ObjectType::Associative(o) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(a) = &o.data else {
            continue;
        };
        for r in a.references.iter().flatten() {
            for (chain, paths) in [
                (&r.xrefs, &r.xref_paths),
                (&r.intersection_objects, &r.intersection_xref_paths),
            ] {
                if chain.last().is_some_and(|h| inserts.contains(h)) {
                    historical.extend(
                        paths
                            .iter()
                            .filter_map(|s| u64::from_str_radix(s.trim(), 16).ok())
                            .filter(|h| *h != 0),
                    );
                }
            }
        }
    }
    historical
}

/// Point the dimensions that measure the reference at its new lines.
fn link_dimensions(
    candidate: &mut Document,
    inserts: &HashSet<Handle>,
    copies: &HashMap<Handle, Handle>,
) {
    let mut valid = HashSet::new();
    for (h, o) in &candidate.objects {
        let ObjectType::Associative(o) = o else {
            continue;
        };
        let AssociativeData::DimensionAssociation(a) = &o.data else {
            continue;
        };
        for (slot, refs) in a.references.iter().enumerate() {
            for (index, r) in refs.iter().enumerate() {
                if r.xrefs.last().is_some_and(|h| inserts.contains(h))
                    && chain_transform(candidate, &r.xrefs).is_some()
                {
                    valid.insert((*h, slot, index));
                }
            }
        }
    }
    let mut reactors = vec![];
    for (h, o) in &mut candidate.objects {
        let ObjectType::Associative(o) = o else {
            continue;
        };
        let AssociativeData::DimensionAssociation(a) = &mut o.data else {
            continue;
        };
        for (slot, refs) in a.references.iter_mut().enumerate() {
            for (index, r) in refs.iter_mut().enumerate() {
                if valid.contains(&(*h, slot, index))
                    && anchors::link_supported_reference(r, inserts, copies)
                {
                    if let Some(copy) = r.xrefs.last() {
                        reactors.push((*copy, *h));
                    }
                }
            }
        }
    }
    for (copy, assoc) in reactors {
        if let Some(e) = candidate.get_entity_mut(copy) {
            if !e.common().reactors.contains(&assoc) {
                e.common_mut().reactors.push(assoc);
            }
        }
    }
}

fn reload_summary(
    candidate: &Document,
    block: Handle,
    pending: &PendingReload,
    packet: &SavedIfcXrefSnapshotV1,
) -> ReloadSummary {
    let old: BTreeSet<_> = pending
        .baseline
        .as_ref()
        .map(|p| p.source_handles.iter().map(|h| h.value()).collect())
        .unwrap_or_default();
    let retained = packet
        .source_handles
        .iter()
        .filter(|h| old.contains(&h.value()))
        .count();
    ReloadSummary {
        retained_lines: retained,
        fresh_lines: packet.source_handles.len() - retained,
        unresolved_references: super::super::unresolved(candidate, None, Some(block)),
        unresolved_dimensions: super::super::unresolved_dimensions(candidate, Some(block))
            .len(),
    }
}

pub fn apply(
    doc: &mut Document,
    name: &str,
    block: Handle,
    read: &XrefRead,
    mode: ApplyMode,
) -> Result<Applied, String> {
    let accept = mode == ApplyMode::ChooseMethod;
    let pending = read
        .ifc_reload
        .as_ref()
        .ok_or("Missing staged IFC reload")?;
    if pending.restore_only && mode != ApplyMode::Materialize {
        return Err("Saved IFC restoration cannot replace a live reference".into());
    }
    let out = usable_projection(doc, block, read, pending, mode)?;
    let guard = pending
        .guard
        .clone()
        .map(Ok)
        .unwrap_or_else(|| transaction::ReloadGuard::capture(doc, block))?;
    let mut packet = pending.packet.clone();
    if pending.bootstrap
        && !accept
        && super::super::reload_policy::choice(doc, block)?
            != Some(super::super::reload_policy::Choice::Current)
    {
        return Err(super::super::METHOD_CHOICE_REQUIRED.into());
    }
    let mut historical = BTreeSet::new();
    if pending.bootstrap || pending.baseline.is_none() {
        historical = historical_keys(doc, name, block);
        packet.issued_handles.extend(&historical);
    } else if let Some(previous) = &pending.baseline {
        validate_loaded_copies(doc, block, previous)?;
    }
    let mut source = out.document.clone();
    validate_source(&source, &packet, pending.view.layers)?;
    if pending.baseline.is_none() {
        retire_keys(pending.view.layers, &mut source, &mut packet, &historical)?;
    }
    if pending.bootstrap {
        let mut probe = doc.clone();
        host::store_references_by_source(&mut probe, block);
        let mut rejected = qualify_bootstrap(
            &mut probe,
            block,
            pending
                .baseline
                .as_ref()
                .ok_or("Missing v2 key recovery baseline")?,
        );
        let baseline = pending
            .baseline
            .as_ref()
            .ok_or("Missing v2 key recovery baseline")?;
        // Historical unresolved paths may be in the tracked namespace even
        // though this is an imported V2 drawing. Never make a FRESH line use
        // such a key; only an independently retained baseline key may survive.
        rejected.extend(
            packet
                .source_handles
                .iter()
                .filter(|h| historical.contains(&h.value()) && !baseline.source_handles.contains(h))
                .map(|h| h.value()),
        );
        retire_keys(pending.view.layers, &mut source, &mut packet, &rejected)?;
    }
    let (candidate, summary, _stored) =
        transaction::stage_materialization(doc, block, &guard, &packet, pending.restore_only, |candidate| {
            host::store_references_by_source(candidate, block);
            if pending.bootstrap {
                qualify_bootstrap(
                    candidate,
                    block,
                    pending
                        .baseline
                        .as_ref()
                        .ok_or("Missing v2 key recovery baseline")?,
                );
            } else if mode != ApplyMode::Materialize {
                if let Some(previous) = &pending.baseline {
                    remap_retired_anchors(candidate, block, previous, &packet);
                }
            }
            let kept = host::snapshot_dependent_layers(candidate, name);
            let kept_handles = host::DependentHandles::of(candidate, name);
            host::unload_reference(candidate, block.value())?;
            host::remove_pipe_symbols(candidate, name);
            host::ensure_block_entities(candidate, name);
            host::merge_xref_display_block(candidate, name, block, source);
            kept_handles.put_back(candidate);
            let copies: HashMap<_, _> = super::super::source_keys(candidate, block)
                .ok_or("IFC block missing after merge")?
                .into_iter()
                .map(|(copy, source)| (source, copy))
                .collect();
            if copies.len() != packet.source_handles.len() {
                return Err("Merged IFC source handle binding is incomplete".into());
            }
            let inserts = inserts_of(candidate, name);
            link_dimensions(candidate, &inserts, &copies);
            // DWG/DXF writers retain this XDATA only with a registered APPID.
            // Register on the candidate so packet and view tag persist atomically.
            super::super::ensure_app(candidate);
            if accept && (pending.bootstrap || pending.baseline.is_none()) {
                super::super::reload_policy::set_choice(
                    candidate,
                    block,
                    super::super::reload_policy::Choice::Current,
                )?;
            }
            for e in candidate.entities_mut() {
                if let EntityType::Insert(i) = e {
                    if i.block_name.eq_ignore_ascii_case(name) {
                        pending.view.set_on_insert(i);
                    }
                }
            }
            if let Some(b) = candidate
                .block_records
                .iter_mut()
                .find(|b| b.handle == block)
            {
                b.flags.is_xref_unloaded = false;
            }
            crate::entities::block_ref::normalize_block_terminators(candidate);
            if candidate.header.retain_xref_visibility {
                host::restore_dependent_layers(candidate, name, kept);
            }
            Ok(reload_summary(candidate, block, pending, &packet))
        })?;
    #[cfg(target_arch = "wasm32")]
    if let Some(proof) = &pending.proof {
        proof.record(block, _stored.ok_or("Missing staged IFC snapshot")?)?;
    }
    transaction::commit_candidate(doc, candidate);
    Ok(Applied::Committed(summary))
}
