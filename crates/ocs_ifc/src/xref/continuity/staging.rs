//! Staging of an attachment or a reload: the generated source drawing and the
//! packet it is bound to, before the host merges either.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::xref::{self, legacy, View};
use super::{
    bootstrap, reconcile, storage, transaction,
    wire::{self, SavedIfcXrefSnapshotV1},
};
use crate::{comparison::project_cad_slice, CadPlan, PlanModel};
use bim_drawing::input::ProjectionProfile;
use document::{Document, EntityType, Handle};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

#[derive(Clone, Debug)]
pub struct PendingReload {
    #[cfg(target_arch = "wasm32")]
    pub proof: Option<storage::AttachProof>,
    pub packet: SavedIfcXrefSnapshotV1,
    pub baseline: Option<SavedIfcXrefSnapshotV1>,
    pub view: View,
    pub bootstrap: bool,
    pub guard: Option<transaction::ReloadGuard>,
    pub restore_only: bool,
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

pub fn initial_with_preview(
    model: &PlanModel,
    path: &Path,
    view: &View,
    preview: Option<std::sync::Arc<crate::preview::Full>>,
) -> Result<(document::ReadOutcome, PendingReload), String> {
    let token = view.token.as_deref().ok_or("Missing tracked IFC scope")?;
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let slice = crate::comparison::project_cad_slice_with_preview(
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
pub fn restore_saved(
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
    let plan = crate::comparison::restore_cad_plan(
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
        let token = xref::fresh_token()?;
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
    layers: crate::layers::LayerMode,
    line: &bim_drawing::compare::ComparisonLine,
) -> Option<&str> {
    use bim_drawing::output::ProjectionRole;
    let style = line.presentation.style.as_deref()?;
    if layers == crate::layers::LayerMode::Standard && style == crate::TERRAIN_LAYER {
        Some(match line.role {
            ProjectionRole::Cut => crate::CUT_LAYER,
            ProjectionRole::Projected => crate::PROJECTION_LAYER,
        })
    } else {
        Some(style)
    }
}

pub fn source_document(
    layers: crate::layers::LayerMode,
    mut cad: CadPlan,
    packet: &SavedIfcXrefSnapshotV1,
    warnings: &[String],
) -> Result<document::ReadOutcome, String> {
    let mut doc = Document::new();
    doc.header.insertion_units = 4;
    xref::register_app(&mut doc, crate::source::APPLICATION);
    if layers == crate::layers::LayerMode::Standard {
        for (entity, line) in cad.entities.iter_mut().zip(&packet.view.lines) {
            if entity.common().layer == crate::TERRAIN_LAYER {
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
pub fn validate_source(doc: &Document, p: &SavedIfcXrefSnapshotV1, layers: crate::layers::LayerMode) -> Result<(), String> {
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
            .get_record(crate::source::APPLICATION)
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

pub fn retire_keys(
    layers: crate::layers::LayerMode,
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
            .get_record(crate::source::APPLICATION)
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

pub fn validate_loaded_copies(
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
    let keys = xref::source_keys(doc, block).ok_or("Missing IFC source binding")?;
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
