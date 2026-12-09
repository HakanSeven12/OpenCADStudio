//! One-time v2 key recovery from ONE current frozen input. This cannot recover
//! a historical IFC revision; absent saved keys and uncertain anchors stay lost.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    legacy, reconcile,
    wire::{self, SavedIfcXrefSnapshotV1},
};
use bim_drawing::{compare::*, input::ProjectionProfile};
use document::EntityType;
use ocs_ifc::{
    comparison::{capture_view, project_cad_slice},
    PlanModel,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path, sync::Arc};

#[derive(Debug)]
pub struct FrozenIfcReloadInput {
    bytes: Arc<Vec<u8>>,
    model: PlanModel,
    digest: String,
}
impl FrozenIfcReloadInput {
    /// Currently pinned to OcsCompatibleV1 preparation (IFClite30, f32, CSG
    /// warnings, full object identity scan). Future backends must supply an
    /// explicit old preparation route before changing this constructor.
    pub fn prepare(bytes: Arc<Vec<u8>>, label: &str) -> Result<Self, String> {
        let model = ocs_ifc::load_model_for_source(&bytes, label)?;
        let digest = Sha256::digest(bytes.as_slice())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(Self {
            bytes,
            model,
            digest,
        })
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn model(&self) -> &PlanModel {
        &self.model
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}

#[derive(Debug)]
pub struct V2Upgrade {
    /// Keys the CURRENT input can recover under the supported frozen v2
    /// recipe, not proof of the drawing's historical IFC or endpoint order.
    pub baseline: SavedIfcXrefSnapshotV1,
    pub next: reconcile::StagedReload,
}

pub fn validate_v2_recipe(view: &ComparisonView) -> Result<(), String> {
    let c = &view.context;
    let stamp = |p: &PolicyStamp, name: &str, config: &str| {
        p.identity.scheme == "ocs.ifc.comparison"
            && p.identity.value == name
            && p.revision == "1"
            && p.configuration == config
    };
    if c.generation.semantics.identity.scheme!="bim-drawing"
        || c.generation.semantics.identity.value!="downward-plan"
        || c.generation.semantics.revision!="2"
        || !stamp(&c.preparation,"prepared-ifclite30-f32","ocs-compatible-v1;CSG=warn;identity=allow-snapshot-local;single-source")
        || !stamp(&c.selection,"depth-selection","depth-range;boundary-margin=0.0001")
        || !stamp(&c.materialization,"cad-lines","millimetres;rounded-uv-key=0.000001m;cut-first;site-terrain-layer;full-contributors")
        || !stamp(&c.recipe,"ocs-ifc-generation","OCS-baseline=eb97af198;IFClite=30.0.0;prepared-f32;projection=bim-drawing:downward-plan /2;CAD-XDATA-v1")
    { return Err("The input is not the qualified frozen OCS v2 preparation/materialization recipe".into()); }
    Ok(())
}

pub fn stage_v2_upgrade(
    input: &FrozenIfcReloadInput,
    path: &Path,
    recipe: &legacy::LegacyRecipe,
    token: &str,
    occupied: &BTreeSet<u64>,
) -> Result<V2Upgrade, String> {
    let model = input.model();
    if recipe.profile != ProjectionProfile::SharedV2
        || model.project_global_id.as_deref() != Some(recipe.project.as_str())
    {
        return Err("Only a validated SharedV2 project view can bootstrap".into());
    }
    let elevation = if recipe.storey.is_empty() && model.storeys.is_empty() {
        0.
    } else {
        let mut levels = model
            .storeys
            .iter()
            .filter(|s| s.global_id.as_deref() == Some(recipe.storey.as_str()));
        match (levels.next(), levels.next()) {
            (Some(level), None) => level.elevation,
            _ => return Err("Bootstrap storey is missing or ambiguous".into()),
        }
    };
    if !recipe.cut.is_finite() || recipe.absolute_cut != elevation + recipe.cut {
        return Err("Bootstrap absolute height does not match the saved view".into());
    }
    let label = path.file_name().unwrap_or_default().to_string_lossy();
    let old_slice = project_cad_slice(
        model,
        &label,
        recipe.absolute_cut,
        recipe.depth,
        ProjectionProfile::SharedV2,
        token,
    )?;
    let mut previous = capture_view(&old_slice).map_err(|e| e.to_string())?;
    validate_v2_recipe(&previous)?;
    // A complete v2 projection can legitimately be empty (for example,
    // coincident object boundaries cancelled by its scene-wide adjacency).
    // It has no recoverable keys; v3 may still produce valid fresh lines.
    let lines: Vec<_> = if old_slice.cad.entities.is_empty() {
        Vec::new()
    } else {
        legacy::generate(model, path, recipe)?
            .document
            .entities()
            .cloned()
            .collect()
    };
    if lines.len() != old_slice.cad.entities.len() {
        return Err("Frozen v2 key/materialization counts differ".into());
    }
    let mut handles = Vec::with_capacity(lines.len());
    for (i, (a, b)) in lines.iter().zip(&old_slice.cad.entities).enumerate() {
        let (EntityType::Line(a), EntityType::Line(b)) = (a, b) else {
            return Err("Frozen v2 materialization is not a line".into());
        };
        let tagged = a
            .common
            .extended_data
            .get_record(ocs_ifc::source::APPLICATION)
            .ok_or("Missing frozen v2 source")?;
        let captured = b
            .common
            .extended_data
            .get_record(ocs_ifc::source::APPLICATION)
            .ok_or("Missing v2 capture source")?;
        if a.start != b.start
            || a.end != b.end
            || a.common.layer != b.common.layer
            || tagged.values.len() != captured.values.len() + 1
            || tagged.values[..captured.values.len()] != captured.values
        {
            return Err("Frozen v2 keys do not bind to the captured final CAD geometry".into());
        }
        let h = a.common.handle;
        if h.value() >> 52 != 1 {
            previous.lines[i].eligibility =
                LineEligibility::Ineligible(IneligibilityReason::SnapshotLocalIdentity);
        }
        handles.push(h);
    }
    let baseline = SavedIfcXrefSnapshotV1 {
        diagnostics: None,
        features: None,
        schema: 1,
        token: token.into(),
        view: previous,
        issued_handles: handles.iter().map(|h| h.value()).collect(),
        source_handles: handles,
        source_digest: input.digest().into(),
        policy: ComparisonPolicy::unchanged_visible_v1().identity,
    };
    wire::encode_packet(&baseline)?;
    let next = project_cad_slice(
        model,
        &label,
        recipe.absolute_cut,
        recipe.depth,
        ProjectionProfile::ObjectScopedV3,
        token,
    )?;
    let next = reconcile::stage_reload(&baseline, &next, input.digest(), occupied)?;
    Ok(V2Upgrade { baseline, next })
}
