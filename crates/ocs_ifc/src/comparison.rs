//! Opt-in capture of final CAD strokes for consumer-owned XREF reconciliation.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{shared_projection::MaterializationEvidence, CadPlan, PlanModel};
use bim_drawing::{compare::*, input::*, output::*};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
#[cfg(test)]
mod capture_tests;
#[cfg(test)]
mod codec_tests;

#[derive(Clone, Debug)]
pub struct ProjectedCadSlice {
    pub cad: CadPlan,
    comparison: ComparisonView,
    source_fingerprints: Vec<[u8; 32]>,
    features: FeatureEvidenceSet,
}
#[derive(Clone, Debug)]
pub struct ComparisonCaptureError(pub String);

impl ProjectedCadSlice {
    /// The revision belongs to the immutable projection, not its editable CAD copy.
    pub fn source_revision(&self) -> &str {
        &self.comparison.sources[0].revision
    }

    /// Check the final CAD copy once before handing both kinds of evidence
    /// to the same transaction. The caller cannot edit between the two reads.
    pub fn capture_pair(&self) -> Result<(ComparisonView, FeatureEvidenceSet), ComparisonCaptureError> {
        check_capture(self)?;
        validate_feature_evidence(&self.comparison, &self.features)
            .map_err(|e| ComparisonCaptureError(e.to_string()))?;
        Ok((self.comparison.clone(), self.features.clone()))
    }
}
impl std::fmt::Display for ComparisonCaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ComparisonCaptureError {}

/// A persistent logical XREF scope is supplied by the host, independently of
/// the file locator/label. Ordinary IFC2PLAN does not retain this evidence.
pub fn project_cad_slice(
    model: &PlanModel,
    file: &str,
    cut: f64,
    depth: f64,
    profile: ProjectionProfile,
    scope: &str,
) -> Result<ProjectedCadSlice, String> {
    project_cad_slice_with_preview(model, file, cut, depth, profile, scope, None)
}

pub fn project_cad_slice_with_preview(
    model: &PlanModel,
    file: &str,
    cut: f64,
    depth: f64,
    profile: ProjectionProfile,
    scope: &str,
    preview: Option<std::sync::Arc<crate::preview::Full>>,
) -> Result<ProjectedCadSlice, String> {
    if scope.trim().is_empty() {
        return Err("A persistent IFC XREF source scope is required".into());
    }
    let (cad, evidence) =
        crate::materialize_with_preview(model, file, cut, depth, profile, true, preview)?;
    let evidence = evidence.ok_or("Comparison evidence was not retained")?;
    let comparison = build_view(model, &cad, evidence, cut, scope)?;
    let source_fingerprints = cad
        .entities
        .iter()
        .map(source_fingerprint)
        .collect::<Result<_, _>>()?;
    #[cfg(target_arch = "wasm32")]
    let mut features = model.prepared.evidence(
        comparison.result_id.clone(),
        comparison.sources[0].identity.clone(),
    )?;
    #[cfg(not(target_arch = "wasm32"))]
    let mut features = model.prepared.feature_evidence(
        comparison.result_id.clone(),
        comparison.sources[0].identity.clone(),
    );
    let captured: HashSet<_> = comparison.objects.iter().map(|o| &o.key).collect();
    features.objects.retain(|e| captured.contains(&e.object));
    let slice = ProjectedCadSlice {
        features,
        cad,
        comparison,
        source_fingerprints,
    };
    check_capture(&slice).map_err(|e| e.to_string())?;
    Ok(slice)
}

/// Optional complete source evidence bound to the same validated CAD capture.
pub fn capture_features(
    slice: &ProjectedCadSlice,
) -> Result<FeatureEvidenceSet, ComparisonCaptureError> {
    check_capture(slice)?;
    validate_feature_evidence(&slice.comparison, &slice.features)
        .map_err(|e| ComparisonCaptureError(e.to_string()))?;
    Ok(slice.features.clone())
}

/// Re-check the binding to actual CAD entities; a locally edited slice is not
/// silently accepted as the previous generated baseline.
pub fn capture_view(slice: &ProjectedCadSlice) -> Result<ComparisonView, ComparisonCaptureError> {
    check_capture(slice)?;
    Ok(slice.comparison.clone())
}

fn check_capture(slice: &ProjectedCadSlice) -> Result<(), ComparisonCaptureError> {
    let error = |s: &str| ComparisonCaptureError(s.into());
    if slice.cad.entities.len() != slice.comparison.lines.len() {
        return Err(error("CAD/comparison stroke counts differ"));
    }
    for (i, (entity, stroke)) in slice
        .cad
        .entities
        .iter()
        .zip(&slice.comparison.lines)
        .enumerate()
    {
        let document::EntityType::Line(line) = entity else {
            return Err(error("Comparison requires straight CAD strokes"));
        };
        if stroke.ends_metres
            != [
                [line.start.x / 1000., line.start.y / 1000.],
                [line.end.x / 1000., line.end.y / 1000.],
            ]
            || stroke.presentation.style.as_deref() != Some(line.common.layer.as_str())
            || line.start.z != 0.
            || line.end.z != 0.
        {
            return Err(error(
                "Materialized CAD geometry/presentation differs from captured generation",
            ));
        }
        if source_fingerprint(entity).map_err(ComparisonCaptureError)?
            != slice.source_fingerprints[i]
        {
            return Err(error("IFC source XDATA differs from captured generation"));
        }
    }
    // Structural validity and suitability for reassociation are separate.
    validate_snapshot(&slice.comparison).map_err(|e| ComparisonCaptureError(e.to_string()))?;
    let semantic = &slice.comparison.context.generation.semantics;
    if semantic.identity.scheme != "bim-drawing"
        || semantic.identity.value != "downward-plan"
        || !["2", "3", "4"].contains(&semantic.revision.as_str())
    {
        return Err(error("Unsupported comparison capture semantics"));
    }
    Ok(())
}

fn source_fingerprint(entity: &document::EntityType) -> Result<[u8; 32], String> {
    let record = entity
        .common()
        .extended_data
        .get_record(crate::source::APPLICATION)
        .ok_or("Missing IFC source XDATA")?;
    let mut hash = Sha256::new();
    for value in &record.values {
        let document::xdata::XDataValue::String(value) = value else {
            return Err("Unsupported IFC source XDATA value".into());
        };
        hash.update((value.len() as u64).to_le_bytes());
        hash.update(value.as_bytes());
    }
    Ok(hash.finalize().into())
}

fn projection_stamp(o: &ProjectionOptions) -> String {
    format!("v1|identity={:?}|snap={:016x}|minimum={:016x}|crease={:016x}|pixels={}|min_pixel={:016x}|absolute_bias={:016x}|pixel_bias={:016x}",o.identity_policy,o.tolerances.edge_snap_metres.to_bits(),o.tolerances.min_segment_metres.to_bits(),o.tolerances.crease_angle_radians.to_bits(),o.visibility.long_side_pixels,o.visibility.min_pixel_metres.to_bits(),o.visibility.absolute_bias_metres.to_bits(),o.visibility.pixel_bias.to_bits())
}

mod restore;
pub use restore::restore_cad_plan;

fn stamp(value: &str, configuration: &str) -> PolicyStamp {
    PolicyStamp {
        identity: PersistentId {
            scheme: "ocs.ifc.comparison".into(),
            value: value.into(),
        },
        revision: "1".into(),
        configuration: configuration.into(),
    }
}

fn build_view(
    model: &PlanModel,
    cad: &CadPlan,
    evidence: MaterializationEvidence,
    cut: f64,
    scope: &str,
) -> Result<ComparisonView, String> {
    let view = evidence.view;
    if view.sources.len() != 1 || cad.entities.len() != evidence.segments.len() {
        return Err("Unsupported IFC source/materialization mapping".into());
    }
    let source = PersistentId {
        scheme: "ocs.ifc.xref.source".into(),
        value: scope.into(),
    };
    let coordinate_system = PersistentId {
        scheme: "ocs.ifc.xref.frame".into(),
        value: scope.into(),
    };
    let object_keys: Vec<_> = view
        .objects
        .iter()
        .map(|o| {
            if o.source.0 != 0 {
                return Err("Unexpected IFC source scope".to_owned());
            }
            Ok(ObjectKey {
                source: source.clone(),
                identity: o.identity.clone(),
            })
        })
        .collect::<Result<_, String>>()?;
    let coverage: HashMap<_, _> = view.coverage.iter().map(|c| (c.object.0, c)).collect();
    let mut objects: Vec<ComparisonObject> = object_keys
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let c = coverage.get(&i).ok_or("Missing IFC coverage record")?;
            let eligibility = if matches!(key.identity, Identity::SnapshotLocal(_)) {
                LineEligibility::Ineligible(IneligibilityReason::SnapshotLocalIdentity)
            } else {
                LineEligibility::Eligible
            };
            Ok(ComparisonObject {
                key: key.clone(),
                eligibility,
                cut: c.cut,
                projection: c.projection,
                occlusion: c.occlusion,
            })
        })
        .collect::<Result<_, String>>()?;
    apply_preparation_scope(
        &mut objects,
        model.prepared.objects(),
        model.geometry_quality(),
    );
    let (occluder_bounds, unknown_occluder) =
        uncertain_occluders(model, cut, view.generation.view.depth_metres);
    let (uncertain_objects, uncertain_all) = uncertain_targets(&evidence.diagnostics);
    let mut lines = vec![];
    for (entity, segments) in cad.entities.iter().zip(evidence.segments) {
        let document::EntityType::Line(line) = entity else {
            return Err("Expected a CAD line".into());
        };
        let actual = [[line.start.x, line.start.y], [line.end.x, line.end.y]];
        let first = *segments.first().ok_or("Missing materialization support")?;
        let role = view.segments[first].role;
        let mut contributors = vec![];
        let uncertain_occlusion = role == ProjectionRole::Projected
            && occluder_bounds.iter().any(|b| {
                (0..2).all(|axis| {
                    let [a, z] = actual.map(|p| p[axis] / 1000. - model.anchor[axis]);
                    a.min(z) <= b.max_metres[axis] + 0.0001
                        && a.max(z) >= b.min_metres[axis] - 0.0001
                })
            });
        let mut eligibility = if uncertain_all || uncertain_occlusion {
            LineEligibility::Ineligible(IneligibilityReason::UncertainSupport)
        } else {
            LineEligibility::Eligible
        };
        for i in segments {
            let segment = &view.segments[i];
            let expected = segment.ends_metres.map(|p| {
                [
                    (p[0] + model.anchor[0]) * 1000.,
                    (p[1] + model.anchor[1]) * 1000.,
                ]
            });
            if expected != actual && [expected[1], expected[0]] != actual {
                eligibility =
                    LineEligibility::Ineligible(IneligibilityReason::UnqualifiedMaterialization);
            }
            for index in &segment.contributors {
                let a = &view.attributions[index.0];
                let object = object_keys[a.origin.object.0].clone();
                if uncertain_objects.contains(&object.identity) {
                    eligibility =
                        LineEligibility::Ineligible(IneligibilityReason::UncertainSupport);
                }
                let material = a
                    .origin
                    .material
                    .map(|m| {
                        let m = &view.materials[m.0];
                        if m.source.0 != 0 {
                            return Err("Unexpected material source".to_owned());
                        }
                        Ok(ScopedIdentity {
                            source: source.clone(),
                            identity: m.identity.clone(),
                        })
                    })
                    .transpose()?;
                let c = ComparisonContributor {
                    object,
                    part: a.origin.part.clone(),
                    material,
                    kind: a.kind,
                    presentation: a.presentation.clone(),
                };
                if !contributors.contains(&c) {
                    contributors.push(c);
                }
            }
        }
        lines.push(ComparisonLine {
            ends_metres: actual.map(|p| p.map(|n| n / 1000.)),
            role,
            contributors,
            presentation: Presentation {
                tone: Tone::Normal,
                style: Some(line.common.layer.clone()),
            },
            eligibility,
        });
    }
    let g = view.generation;
    let o = &g.options;
    let projection_configuration = projection_stamp(o);
    Ok(ComparisonView{snapshot_contract_version:if g.generator.output_contract_version==2 {2} else {1},result_id:g.result_id,
        context:ComparisonContext{coordinate_system,view:OrthographicView{frame:ViewFrame{origin_metres:[0.,0.,cut],right:g.view.frame.right,up:g.view.frame.up,forward:g.view.frame.forward},depth_metres:g.view.depth_metres,crop:None},
            preparation:stamp("prepared-ifclite30-f32","ocs-compatible-v1;CSG=warn;identity=allow-snapshot-local;single-source"),
            selection:stamp("depth-selection",if g.generator.semantics.revision=="1" {"all"} else {"depth-range;boundary-margin=0.0001"}),
            materialization:stamp("cad-lines","millimetres;rounded-uv-key=0.000001m;cut-first;site-terrain-layer;full-contributors"),
            recipe:stamp("ocs-ifc-generation",&format!("OCS-baseline=eb97af198;IFClite=30.0.0;prepared-f32;projection={}:{} /{};CAD-XDATA-v1",g.generator.semantics.identity.scheme,g.generator.semantics.identity.value,g.generator.semantics.revision)),projection_configuration,generation:g.generator,scene_revision:g.scene_revision,preparation_revision:g.preparation.revision},
        sources:vec![SourceSnapshot{identity:source,revision:view.sources[0].revision.clone()}],objects,lines,completion:view.completion,
        preparation:if unknown_occluder { PreparationQualification::UnlocalizedFailure } else { model.comparison_preparation }})
}

/// A degraded surface can hide neighboring strokes. Limit this uncertainty to
/// its available projected bounds in the active depth range: those bounds, and
/// whether some surface has none.
fn uncertain_occluders(
    model: &PlanModel,
    cut: f64,
    depth: f64,
) -> (Vec<&bim_drawing_ifc::Bounds3>, bool) {
    let local_cut = cut - model.anchor[2];
    let mut unknown_occluder = false;
    let mut occluder_bounds = Vec::new();
    for step in &model.geometry_quality().affected_step_ids {
        let bounds = model
            .prepared
            .objects()
            .iter()
            .find(|o| o.step_id == *step)
            .and_then(|o| o.bounds_local_metres.as_ref());
        match bounds {
            Some(b)
                if b.min_metres[2] <= local_cut + 0.0001
                    && b.max_metres[2] >= local_cut - depth - 0.0001 =>
            {
                occluder_bounds.push(b)
            }
            Some(_) => {}
            None => unknown_occluder = true,
        }
    }
    (occluder_bounds, unknown_occluder)
}

/// The objects a diagnostic puts in doubt, and whether one doubts the whole
/// view.
fn uncertain_targets(diagnostics: &[Diagnostic]) -> (HashSet<Identity>, bool) {
    let mut uncertain_objects = HashSet::new();
    let mut uncertain_all = false;
    for d in diagnostics {
        if d.severity == Severity::Info || d.code == "identity.snapshot_local" {
            continue;
        }
        match &d.target {
            DiagnosticTarget::Object(k) => {
                uncertain_objects.insert(k.identity.clone());
            }
            _ => uncertain_all = true,
        }
    }
    (uncertain_objects, uncertain_all)
}

pub(super) fn apply_preparation_scope(
    objects: &mut [ComparisonObject],
    metadata: &[bim_drawing_ifc::IfcObjectMetadata],
    quality: &bim_drawing_ifc::IfcGeometryQuality,
) {
    let affected: HashSet<_> = metadata
        .iter()
        .filter(|o| quality.affected_step_ids.contains(&o.step_id))
        .filter_map(|o| o.global_id.as_deref())
        .collect();
    for object in objects {
        if object.eligibility != LineEligibility::Eligible {
            continue;
        }
        let known = matches!(&object.key.identity,Identity::Persistent(id) if id.scheme=="ifc.globalid" && affected.contains(id.value.as_str()));
        if quality.unlocalized || known {
            object.eligibility =
                LineEligibility::Ineligible(IneligibilityReason::PreparationFailure);
        }
    }
}
