//! Actual host integration. Pending work belongs to its drawing, never a
//! process-global handle map. Preview acceptance rechecks the frozen guard.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::super::{legacy, View};
use super::{
    anchors, bootstrap, reconcile, storage, transaction,
    wire::{self, SavedIfcXrefSnapshotV1},
};
use crate::io::xref::{self as host, XrefRead};
use bim_drawing::{
    compare::{AssociationComparison, ComparisonLineIndex, PointOutcome, PointQuery},
    input::ProjectionProfile,
};
use document::{
    objects::{AssociativeData, ObjectType},
    types::{Transform, Vector3},
    Document, EntityType, Handle,
};
use ocs_ifc::{
    comparison::project_cad_slice,
    CadPlan, PlanModel,
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
};

#[derive(Clone, Debug)]
pub struct PendingReload {
    #[cfg(target_arch = "wasm32")]
    pub(in super::super) proof: Option<storage::AttachProof>,
    pub packet: SavedIfcXrefSnapshotV1,
    pub baseline: Option<SavedIfcXrefSnapshotV1>,
    pub view: View,
    pub bootstrap: bool,
    pub guard: Option<transaction::ReloadGuard>,
    pub(in super::super) restore_only: bool,
}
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
    let before = super::super::unresolved_slots(doc, None, Some(block));
    let after = super::super::unresolved_slots(&candidate, None, Some(block));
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

fn accepted_diagnostics(
    model: &PlanModel,
    cad: &CadPlan,
    packet: &SavedIfcXrefSnapshotV1,
    extra: Option<&str>,
) -> wire::SavedDiagnostics {
    let quality = model.geometry_quality();
    let geometry_warning = quality.unlocalized
        || !quality.affected_step_ids.is_empty()
        || packet.view.lines.iter().any(|l| {
            matches!(
                l.eligibility,
                bim_drawing::compare::LineEligibility::Ineligible(
                    bim_drawing::compare::IneligibilityReason::UncertainSupport
                        | bim_drawing::compare::IneligibilityReason::PreparationFailure
                        | bim_drawing::compare::IneligibilityReason::IncompleteCoverage
                )
            )
        });
    wire::SavedDiagnostics::bounded(
        model
            .preparation_warnings
            .iter()
            .map(|w| format!("IFC preparation: {w}"))
            .chain(cad.warnings.iter().map(|w| format!("Projection: {w}")))
            .chain(extra.map(|w| format!("Line correspondence: {w}"))),
        geometry_warning,
        quality.unlocalized,
        quality.affected_step_ids.iter().copied(),
    )
}
fn record_diagnostics(
    model: &PlanModel,
    cad: &CadPlan,
    packet: &mut SavedIfcXrefSnapshotV1,
    extra: Option<&str>,
) {
    packet.diagnostics = Some(accepted_diagnostics(model, cad, packet, extra));
    packet.schema = if packet.view.snapshot_contract_version == 2 {
        4
    } else {
        3
    };
}

pub fn initial(
    model: &PlanModel,
    path: &Path,
    view: &View,
) -> Result<(document::ReadOutcome, PendingReload), String> {
    initial_with_preview(model, path, view, None)
}

pub(crate) fn initial_with_preview(
    model: &PlanModel,
    path: &Path,
    view: &View,
    preview: Option<std::sync::Arc<ocs_ifc::preview::Full>>,
) -> Result<(document::ReadOutcome, PendingReload), String> {
    let token = view.token.as_deref().ok_or("Missing tracked IFC scope")?;
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let slice = ocs_ifc::comparison::project_cad_slice_with_preview(
        model,
        &file,
        view.elevation(model)?,
        view.depth,
        view.profile,
        token,
        preview,
    )?;
    if slice.cad.entities.is_empty() {
        return Err("No lines at this cut height or within the view depth.".into());
    }
    let mut staged = reconcile::stage_initial(&slice, slice.source_revision(), token, &BTreeSet::new())?;
    record_diagnostics(model, &staged.cad, &mut staged.packet, None);
    let outcome = source_document(view.layers, staged.cad, &staged.packet, &model.preparation_warnings)?;
    Ok((
        outcome,
        PendingReload {
            #[cfg(target_arch = "wasm32")]
            proof: None,
            packet: staged.packet,
            baseline: None,
            view: view.tracked(view.profile, token)?,
            bootstrap: false,
            restore_only: false,
            guard: None,
        },
    ))
}

/// Only rebuild a stripped, previously accepted display block. A loaded
/// reference, changed IFC, old recipe or incomplete binding takes the normal path.
pub(in super::super) fn restore_saved(
    bytes: &[u8],
    path: &Path,
    view: &View,
    doc: &Document,
    block: Handle,
    preview: Option<storage::InstalledSnapshot>,
) -> Option<(document::ReadOutcome, PendingReload)> {
    if view.profile != ProjectionProfile::Current
        || view.accepted_generation != Some(4)
        || doc.entities().any(|e| e.common().owner_handle == block)
    {
        return None;
    }
    let token = view.token.as_ref()?;
    let (guard, saved) = transaction::ReloadGuard::capture_with_preview(doc, block, preview).ok()?;
    let packet = saved?;
    if &packet.token != token || packet.schema != 4
        || packet.view.context.view.depth_metres != view.depth
        || packet.view.sources.first()?.revision != packet.source_digest
    {
        return None;
    }
    let diagnostics = packet.diagnostics.as_ref()?;
    let plan = ocs_ifc::comparison::restore_cad_plan(
        bytes, path.file_name()?.to_str()?, &view.project, &view.storey,
        view.cut, &packet.view,
    )?;
    let plan = reconcile::bind_lines(plan, &packet, &BTreeSet::new()).ok()?;
    let source = source_document(view.layers, plan, &packet, &diagnostics.messages).ok()?;
    Some((source, PendingReload {
        #[cfg(target_arch = "wasm32")]
        proof: None,
        baseline: Some(packet.clone()),
        packet,
        view: view.clone(),
        bootstrap: false,
        guard: Some(guard),
        restore_only: true,
    }))
}

pub fn prepare(
    input: &bootstrap::FrozenIfcReloadInput,
    path: &Path,
    view: &View,
    doc: &Document,
    block: Handle,
) -> Result<(document::ReadOutcome, PendingReload), String> {
    let (guard, saved) = transaction::ReloadGuard::capture_with_snapshot(doc, block)?;
    let guard = Some(guard);
    let model = input.model();
    if let Some(token) = &view.token {
        let previous = saved.ok_or("Tracked IFC view has no saved comparison snapshot")?;
        let semantics = &previous.view.context.generation.semantics;
        let expected = match (view.profile, view.accepted_generation) {
            (ProjectionProfile::SharedV2, Some(2)) => "2",
            (ProjectionProfile::Current, Some(3)) => "3",
            (ProjectionProfile::Current, Some(4)) => "4",
            _ => return Err("Unsupported tracked generation".into()),
        };
        if previous.token != *token
            || semantics.revision != expected
            || previous.view.context.view.depth_metres != view.depth
        {
            return Err("IFC view metadata does not bind to its saved snapshot".into());
        }
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let slice = project_cad_slice(
            model,
            &file,
            view.elevation(model)?,
            view.depth,
            ProjectionProfile::Current,
            token,
        )?;
        let mut next =
            reconcile::stage_reload(&previous, &slice, input.digest(), &BTreeSet::new())?;
        record_diagnostics(
            model,
            &next.cad,
            &mut next.packet,
            next.reuse_refusal.as_deref(),
        );
        let target = view.tracked(ProjectionProfile::Current, token)?;
        let mut warnings = model.preparation_warnings.clone();
        if let Some(refusal) = next.reuse_refusal {
            warnings.push(format!("IFC line bindings were not reused: {refusal}"));
        }
        let out = source_document(view.layers, next.cad, &next.packet, &warnings)?;
        Ok((
            out,
            PendingReload {
                #[cfg(target_arch = "wasm32")]
                proof: None,
                packet: next.packet,
                baseline: Some(previous),
                view: target,
                bootstrap: false,
                restore_only: false,
                guard,
            },
        ))
    } else {
        if saved.is_some() {
            return Err("Saved IFC snapshot has no matching tracked view tag".into());
        }
        if view.profile != ProjectionProfile::SharedV2 {
            return Err("Legacy v1 is never upgraded automatically".into());
        }
        let token = super::super::fresh_token()?;
        let recipe = legacy::LegacyRecipe {
            project: view.project.clone(),
            storey: view.storey.clone(),
            cut: view.cut,
            absolute_cut: view.elevation(model)?,
            depth: view.depth,
            profile: ProjectionProfile::SharedV2,
        };
        let mut upgrade =
            bootstrap::stage_v2_upgrade(input, path, &recipe, &token, &BTreeSet::new())?;
        record_diagnostics(
            model,
            &upgrade.next.cad,
            &mut upgrade.next.packet,
            upgrade.next.reuse_refusal.as_deref(),
        );
        let target = view.tracked(ProjectionProfile::Current, &token)?;
        let out = source_document(
            view.layers,
            upgrade.next.cad,
            &upgrade.next.packet,
            &model.preparation_warnings,
        )?;
        Ok((
            out,
            PendingReload {
                #[cfg(target_arch = "wasm32")]
                proof: None,
                packet: upgrade.next.packet,
                baseline: Some(upgrade.baseline),
                view: target,
                bootstrap: true,
                restore_only: false,
                guard,
            },
        ))
    }
}

// The stored comparison recipe still records IFC-TERRAIN for site-only
// spans. Resolve the visible layer without changing that evidence or its keys.
fn display_role(
    layers: ocs_ifc::layers::LayerMode,
    line: &bim_drawing::compare::ComparisonLine,
) -> Option<&str> {
    use bim_drawing::output::ProjectionRole;
    let style = line.presentation.style.as_deref()?;
    if layers == ocs_ifc::layers::LayerMode::Standard && style == ocs_ifc::TERRAIN_LAYER {
        Some(match line.role {
            ProjectionRole::Cut => ocs_ifc::CUT_LAYER,
            ProjectionRole::Projected => ocs_ifc::PROJECTION_LAYER,
        })
    } else {
        Some(style)
    }
}

fn source_document(
    layers: ocs_ifc::layers::LayerMode,
    mut cad: CadPlan,
    packet: &SavedIfcXrefSnapshotV1,
    warnings: &[String],
) -> Result<document::ReadOutcome, String> {
    let mut doc = Document::new();
    doc.header.insertion_units = 4;
    super::super::register_app(&mut doc, ocs_ifc::source::APPLICATION);
    if layers == ocs_ifc::layers::LayerMode::Standard {
        for (entity, line) in cad.entities.iter_mut().zip(&packet.view.lines) {
            if entity.common().layer == ocs_ifc::TERRAIN_LAYER {
                entity.common_mut().layer = display_role(layers, line)
                    .ok_or("Missing IFC comparison style")?.to_owned();
            }
        }
    }
    // Layer zero in a referenced block inherits the host INSERT's layer.
    layers.apply(&mut doc, &mut cad.entities, "0")?;
    for warning in warnings.iter().chain(&cad.warnings) {
        doc.notifications.notify(
            document::notification::NotificationType::Warning,
            warning.clone(),
        );
    }
    for entity in cad.entities {
        doc.add_entity(entity).map_err(|e| e.to_string())?;
    }
    validate_source(&doc, packet, layers)?;
    let stats = document::ReadStats {
        stream_completed: true,
        output_entities: packet.view.lines.len(),
        ..Default::default()
    };
    Ok(document::ReadOutcome::new(doc, stats))
}
fn validate_source(doc: &Document, p: &SavedIfcXrefSnapshotV1, layers: ocs_ifc::layers::LayerMode) -> Result<(), String> {
    wire::validate(p)?;
    if doc.entities().count() != p.view.lines.len() {
        return Err("Staged IFC source/snapshot count mismatch".into());
    }
    for (i, h) in p.source_handles.iter().enumerate() {
        let Some(EntityType::Line(line)) = doc.get_entity(*h) else {
            return Err("Staged IFC source handle missing".into());
        };
        let ends = [
            [line.start.x / 1000., line.start.y / 1000.],
            [line.end.x / 1000., line.end.y / 1000.],
        ];
        let keys: Vec<_> = line
            .common
            .extended_data
            .get_record(ocs_ifc::source::APPLICATION)
            .ok_or("Missing staged IFC source")?
            .values
            .iter()
            .filter_map(|v| match v {
                document::xdata::XDataValue::String(s) => s.strip_prefix("xref-key="),
                _ => None,
            })
            .collect();
        if ends != p.view.lines[i].ends_metres
            || line.start.z != 0.
            || line.end.z != 0.
            || display_role(layers, &p.view.lines[i])
                .map(|role| layers.name(&line.common, role, "0")).as_deref()
                != Some(line.common.layer.as_str())
            || keys.len() != 1
            || u64::from_str_radix(keys[0], 16).ok() != Some(h.value())
        {
            return Err("Staged IFC CAD does not bind to its comparison snapshot".into());
        }
    }
    Ok(())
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

fn retire_keys(
    layers: ocs_ifc::layers::LayerMode,
    source: &mut Document,
    p: &mut SavedIfcXrefSnapshotV1,
    keys: &BTreeSet<u64>,
) -> Result<(), String> {
    let mut next = p
        .issued_handles
        .range((1 << 51)..(1 << 52))
        .next_back()
        .map_or(1 << 51, |h| h + 1);
    for handle in &mut p.source_handles {
        if !keys.contains(&handle.value()) {
            continue;
        }
        while next < 1 << 52 && p.issued_handles.contains(&next) {
            next += 1;
        }
        if next >= 1 << 52 {
            return Err("IFC source handle namespace exhausted".into());
        }
        let mut entity = source
            .get_entity(*handle)
            .ok_or("Retired IFC line missing")?
            .clone();
        source.remove_entity(*handle);
        let fresh = Handle::new(next);
        p.issued_handles.insert(next);
        next += 1;
        let common = entity.common_mut();
        common.handle = fresh;
        let mut data = common
            .extended_data
            .get_record(ocs_ifc::source::APPLICATION)
            .ok_or("IFC source missing")?
            .clone();
        for v in &mut data.values {
            if let document::xdata::XDataValue::String(s) = v {
                if s.starts_with("xref-key=") {
                    *s = format!("xref-key={:X}", fresh.value());
                }
            }
        }
        common.extended_data.upsert_record(data);
        source.add_entity(entity).map_err(|e| e.to_string())?;
        *handle = fresh;
    }
    validate_source(source, p, layers)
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
        if let Some(keys) = super::super::source_keys(doc, block) {
            historical.extend(keys.into_values().map(|h| h.value()));
        }
        let inserts: HashSet<_> = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case(name) => {
                    Some(i.common.handle)
                }
                _ => None,
            })
            .collect();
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
            let inserts: HashSet<_> = candidate
                .entities()
                .filter_map(|e| match e {
                    EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case(name) => {
                        Some(i.common.handle)
                    }
                    _ => None,
                })
                .collect();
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
                            && anchors::link_supported_reference(r, &inserts, &copies)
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
            Ok(ReloadSummary {
                retained_lines: retained,
                fresh_lines: packet.source_handles.len() - retained,
                unresolved_references: super::super::unresolved(candidate, None, Some(block)),
                unresolved_dimensions: super::super::unresolved_dimensions(candidate, Some(block))
                    .len(),
            })
        })?;
    #[cfg(target_arch = "wasm32")]
    if let Some(proof) = &pending.proof {
        proof.record(block, _stored.ok_or("Missing staged IFC snapshot")?)?;
    }
    transaction::commit_candidate(doc, candidate);
    Ok(Applied::Committed(summary))
}

pub(super) fn validate_loaded_copies(
    doc: &Document,
    block: Handle,
    previous: &SavedIfcXrefSnapshotV1,
) -> Result<(), String> {
    let count = doc
        .entities()
        .filter(|e| e.common().owner_handle == block && matches!(e, EntityType::Line(_)))
        .count();
    if count == 0 {
        return Ok(());
    } // Saved files legitimately strip the generated body.
    let keys = super::super::source_keys(doc, block).ok_or("Missing IFC source binding")?;
    let expected: HashMap<_, _> = previous
        .source_handles
        .iter()
        .zip(&previous.view.lines)
        .map(|(h, l)| (*h, l.ends_metres))
        .collect();
    let unique: BTreeSet<_> = keys.values().copied().collect();
    if count != keys.len() || keys.len() != expected.len() || unique.len() != keys.len() {
        return Err("Loaded IFC body does not bind to its saved snapshot".into());
    }
    for (copy, key) in keys {
        let Some(EntityType::Line(l)) = doc.get_entity(copy) else {
            return Err("Loaded IFC source is not a line".into());
        };
        let e = expected
            .get(&key)
            .ok_or("Loaded IFC source key is not in its snapshot")?;
        for (p, q) in [(l.start, e[0]), (l.end, e[1])] {
            if (p.x / 1000. - q[0]).hypot(p.y / 1000. - q[1]) > 1e-6 || p.z != 0. {
                return Err(
                    "Loaded IFC geometry was edited; regenerate or reassociate explicitly".into(),
                );
            }
        }
    }
    Ok(())
}
