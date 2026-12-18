//! Reconstruct an already accepted current drawing without evaluating its geometry again.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::{IfcElement, PlanLine, CUT_LAYER, PROJECTION_LAYER, TERRAIN_LAYER};
use std::collections::BTreeMap;

/// Only accepts uniquely identified contributors and the exact current recipe.
/// Any ambiguity falls back to the existing full IFC preparation path.
pub fn restore_cad_plan(
    bytes: &[u8],
    file: &str,
    project: &str,
    storey: &str,
    cut: f64,
    saved: &ComparisonView,
) -> Option<CadPlan> {
    let c = &saved.context;
    let [source] = saved.sources.as_slice() else {
        return None;
    };
    if saved.lines.is_empty() || saved.snapshot_contract_version != 2
        || c.generation.semantics.revision != "4"
        || c.generation.output_contract_version != 2
        || c.scene_revision != source.revision
        || c.projection_configuration != projection_stamp(&crate::shared_projection::projection_options(ProjectionProfile::Current))
        || c.selection != stamp("depth-selection","depth-range;boundary-margin=0.0001")
        || c.preparation != stamp("prepared-ifclite30-f32","ocs-compatible-v1;CSG=warn;identity=allow-snapshot-local;single-source")
        || c.materialization != stamp("cad-lines","millimetres;rounded-uv-key=0.000001m;cut-first;site-terrain-layer;full-contributors")
        || c.recipe != stamp("ocs-ifc-generation","OCS-baseline=eb97af198;IFClite=30.0.0;prepared-f32;projection=bim-drawing:downward-plan /4;CAD-XDATA-v1")
        || c.view.crop.is_some() || c.view.frame.right != [1.,0.,0.]
        || c.view.frame.up != [0.,1.,0.] || c.view.frame.forward != [0.,0.,-1.]
        || bim_drawing_ifc::ifc_source_revision(bytes) != source.revision
    { return None; }
    let metadata = bim_drawing_ifc::read_ifc_reference_metadata(bytes)?;
    if metadata.project != project
        || c.view.frame.origin_metres != [0., 0., metadata.elevations.get(storey)? + cut]
    {
        return None;
    }
    let mut sources = BTreeMap::new();
    let mut lines = Vec::with_capacity(saved.lines.len());
    for line in &saved.lines {
        let mut ids = Vec::with_capacity(line.contributors.len());
        let mut terrain = true;
        for contributor in &line.contributors {
            let Identity::Persistent(id) = &contributor.object.identity else {
                return None;
            };
            if id.scheme != "ifc.globalid" || contributor.object.source != source.identity {
                return None;
            }
            let (step, kind) = metadata.products.get(&id.value)?;
            terrain &= kind == "IFCSITE";
            sources.entry(*step).or_insert_with(|| IfcElement {
                global_id: Some(id.value.clone()),
                ifc_type: kind.clone(),
            });
            ids.push(*step);
        }
        if ids.is_empty() {
            return None;
        }
        ids.sort_unstable();
        ids.dedup();
        let layer = if terrain {
            TERRAIN_LAYER
        } else if line.role == ProjectionRole::Cut {
            CUT_LAYER
        } else {
            PROJECTION_LAYER
        };
        if line.presentation.style.as_deref() != Some(layer) {
            return None;
        }
        let [start, end] = line.ends_metres.map(|[x, y]| [x * 1000., y * 1000., 0.]);
        // Require an exact round trip through the existing CAD validation.
        if [start, end].map(|p| [p[0] / 1000., p[1] / 1000.]) != line.ends_metres {
            return None;
        }
        lines.push(PlanLine {
            start,
            end,
            layer,
            sources: ids,
        });
    }
    let revision = bytes
        .strip_prefix(&[0xef, 0xbb, 0xbf])
        .map(bim_drawing_ifc::ifc_source_revision)
        .unwrap_or_else(|| source.revision.clone());
    let entities =
        crate::materialize_lines(lines, file, &revision, Some(project), &sources, true).ok()?;
    Some(CadPlan {
        entities,
        warnings: vec![],
    })
}
