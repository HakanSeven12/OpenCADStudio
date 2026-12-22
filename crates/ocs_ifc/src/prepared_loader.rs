// IFC preparation bridge; geometry is owned by bim-drawing-ifc.
// Copyright 2026 Bjorn Fidder. LGPL-3.0-or-later.
use super::*;
use bim_drawing::output::PersistentId;
use bim_drawing_ifc::{
    load_ifc_for_continuity, load_ifc_with_policy, IfcCsgFailurePolicy, IfcIdentityPolicy,
    IfcLoadOptions, IfcLoadPolicy, IfcPreparationProfile, IfcSourceDescriptor,
};

pub(super) enum Mode<'a> {
    Basic,
    Continuity(Option<&'a IfcLoadCancellation>),
}

pub(super) fn load(bytes: &[u8], label: &str, mode: Mode<'_>) -> Result<PlanModel, String> {
    #[cfg(windows)]
    if let Mode::Continuity(Some(cancel)) = mode {
        if super::worker::available(bytes.len()) {
            let loaded = super::worker::prepare(bytes, label, cancel)?;
            return finish(bytes, loaded);
        }
    }
    finish(bytes, prepare(bytes, label, mode)?)
}

pub(super) type Loaded = (bim_drawing_ifc::PreparedIfc, Vec<(String, String)>);

pub(super) fn prepare(bytes: &[u8], label: &str, mode: Mode<'_>) -> Result<Loaded, String> {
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
    let report = match mode {
        Mode::Basic => load_ifc_with_policy(bytes, &options, policy),
        Mode::Continuity(None) => load_ifc_for_continuity(bytes, &options, policy),
        Mode::Continuity(Some(cancel)) => {
            bim_drawing_ifc::load_ifc_for_continuity_cancellable(bytes, &options, policy, cancel)
        }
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
    Ok((
        report.model,
        report
            .diagnostics
            .into_iter()
            .map(|d| (d.code.to_owned(), d.message))
            .collect(),
    ))
}

pub(super) fn finish(bytes: &[u8], (model, diagnostics): Loaded) -> Result<PlanModel, String> {
    #[cfg(target_arch = "wasm32")]
    let model = crate::preview::web::Prepared::Local(Box::new(model));
    finish_model(bytes, model, diagnostics)
}

pub(crate) fn finish_model(
    bytes: &[u8],
    #[cfg(not(target_arch = "wasm32"))] model: bim_drawing_ifc::PreparedIfc,
    #[cfg(target_arch = "wasm32")] model: crate::preview::web::Prepared,
    diagnostics: Vec<(String, String)>,
) -> Result<PlanModel, String> {
    let mut warnings = Vec::new();
    for (code, message) in diagnostics {
        if code == "ifc.geometry_diagnostics" {
            log::info!("IFC preparation: {code}: {message}");
        } else {
            log::warn!("IFC preparation: {code}: {message}");
            warnings.push(format!("{code}: {message}"));
        }
    }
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
        revision: bytes
            .strip_prefix(&[0xef, 0xbb, 0xbf])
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
        preparation_warnings: warnings,
        prepared: model,
    })
}
