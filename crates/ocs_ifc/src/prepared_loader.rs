// IFC preparation bridge; geometry is owned by bim-drawing-ifc.
// Copyright 2026 Bjorn Fidder. LGPL-3.0-or-later.
use super::*;
use bim_drawing::output::PersistentId;
use bim_drawing_ifc::{
    load_ifc_for_continuity, load_ifc_with_policy, IfcCsgFailurePolicy, IfcIdentityPolicy,
    IfcLoadOptions, IfcLoadPolicy, IfcPreparationProfile, IfcSourceDescriptor,
};

pub(super) fn load(bytes: &[u8], label: &str, continuity: bool) -> Result<PlanModel, String> {
    // This adapter supports one input per prepared model. The caller supplies its
    // source name at load time; it is not inferred anew for each projection.
    let label = if label.is_empty() {
        "ocs-ifc-input"
    } else {
        label
    };
    let options = IfcLoadOptions {
        source: IfcSourceDescriptor {
            identity: PersistentId {
                scheme: "ocs.ifc.input".into(),
                value: label.into(),
            },
            coordinate_system: PersistentId {
                scheme: "ocs.ifc.frame".into(),
                value: label.into(),
            },
        },
        profile: IfcPreparationProfile::OcsCompatibleV1,
    };
    let policy = IfcLoadPolicy {
        csg_failures: IfcCsgFailurePolicy::Warn,
        object_identity: IfcIdentityPolicy::AllowSnapshotLocal,
    };
    let report = if continuity {
        load_ifc_for_continuity(bytes, &options, policy)
    } else {
        load_ifc_with_policy(bytes, &options, policy)
    }
    .map_err(|e| {
        if e.code == "ifc.invalid_step" {
            format!(
                "Choose an IFC file with STEP content (.ifc). {}: {}",
                e.code, e.message
            )
        } else {
            format!("{}: {}", e.code, e.message)
        }
    })?;
    for d in &report.diagnostics {
        if d.code == "ifc.geometry_diagnostics" {
            log::info!("IFC preparation: {}: {}", d.code, d.message);
        } else {
            log::warn!("IFC preparation: {}: {}", d.code, d.message);
        }
    }
    let model = report.model;
    if model.objects().is_empty() {
        return Err("IFClite found no usable building geometry.".into());
    }
    Ok(PlanModel {
        anchor: model.frame_origin_metres(),
        storeys: model
            .storeys()
            .iter()
            .map(|s| Storey {
                id: s.step_id,
                global_id: s.global_id.clone(),
                name: s.name.clone(),
                elevation: s.elevation_metres,
            })
            .collect(),
        project_global_id: model.project_global_id().map(str::to_owned),
        // Keep OCS's normalized-BOM digest for existing snapshot-local XREF keys.
        // The shared model retains its independent raw-byte source revision.
        revision: bytes.strip_prefix(&[0xef, 0xbb, 0xbf])
            .map(bim_drawing_ifc::ifc_source_revision)
            .unwrap_or_else(|| model.source_revision().to_owned()),
        object_layers: super::layers::model_layers(
            model.objects().iter().map(|o| o.ifc_type.as_str()),
        ),
        sources: model
            .objects()
            .iter()
            .map(|o| {
                (
                    o.step_id,
                    IfcElement {
                        global_id: o.global_id.clone(),
                        ifc_type: o.ifc_type.clone(),
                    },
                )
            })
            .collect(),
        comparison_preparation: if model.geometry_quality().unlocalized {
            bim_drawing::compare::PreparationQualification::UnlocalizedFailure
        } else {
            bim_drawing::compare::PreparationQualification::Qualified
        },
        preparation_warnings: report
            .diagnostics
            .iter()
            .filter(|d| d.code != "ifc.geometry_diagnostics")
            .map(|d| format!("{}: {}", d.code, d.message))
            .collect(),
        prepared: model,
    })
}
