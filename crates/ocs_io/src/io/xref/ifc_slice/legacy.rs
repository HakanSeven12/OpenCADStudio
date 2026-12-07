//! Frozen v1/v2 source-key recipe, extracted from eb97af198. Projection itself
//! remains in bim-drawing. Do not feed a newly prepared backend into this recipe
//! and claim historical keys without independently qualifying that preparation.
// SPDX-License-Identifier: GPL-3.0-or-later
use bim_drawing::input::ProjectionProfile;
use document::{
    tables::{AppId, Layer},
    types::{LineWeight, Vector3},
    xdata::XDataValue,
    Document, EntityType, Handle,
};
use ocs_ifc::{self as ifc_plan, PlanModel};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
const LINE_KEY_PREFIX: &str = "xref-key=";

#[derive(Clone, Debug)]
pub struct LegacyRecipe {
    pub project: String,
    pub storey: String,
    pub cut: f64,
    pub absolute_cut: f64,
    pub depth: f64,
    pub profile: ProjectionProfile,
}
fn register_app(doc: &mut Document, name: &str) {
    if doc.app_ids.get(name).is_none() {
        let mut app = AppId::new(name);
        app.handle = doc.allocate_handle();
        let _ = doc.app_ids.add(app);
    }
}
type Endpoints = [[i64; 3]; 2];

fn line_points(line: &document::entities::Line, origin: Vector3) -> Endpoints {
    let local = |point: Vector3| {
        let p = point - origin;
        [p.x, p.y, p.z].map(|value| (value * 10.0).round() as i64)
    };
    let mut ends = [local(line.start), local(line.end)];
    ends.sort_unstable();
    ends
}

fn min_point(a: Vector3, b: Vector3) -> Vector3 {
    Vector3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z))
}

fn hash_points(hash: &mut Sha256, points: Endpoints) {
    for coordinate in points.into_iter().flatten() {
        hash.update(coordinate.to_le_bytes());
    }
}

fn handle(hash: Sha256, kind: u64) -> Handle {
    let digest = hash.finalize();
    let n = u64::from_le_bytes(digest[..8].try_into().unwrap());
    Handle::new((kind << 52) | (n & ((1 << 52) - 1)))
}

pub fn generate(
    model: &PlanModel,
    path: &Path,
    view: &LegacyRecipe,
) -> Result<document::ReadOutcome, String> {
    let domain = match view.profile {
        ProjectionProfile::OcsLegacyV1 => b"ocs-ifc-slice-v1\0".as_slice(),
        ProjectionProfile::SharedV2 => b"ocs-ifc-slice-shared-v2\0".as_slice(),
        ProjectionProfile::ObjectScopedV3 => {
            return Err("The frozen IFC key recipe supports only v1/v2".into())
        }
    };
    let basename = path.file_name().unwrap_or_default().to_string_lossy();
    let plan = ifc_plan::cad_plan_with_profile(
        model,
        &basename,
        view.absolute_cut,
        view.depth,
        view.profile,
    )?;
    let mut ids_seen = HashMap::new();
    let mut ambiguous: HashSet<String> = model.ambiguous_global_ids().map(str::to_owned).collect();
    let mut lines = Vec::new();
    for entity in plan.entities {
        let EntityType::Line(line) = entity else {
            return Err("Unexpected entity in IFC slice".into());
        };
        let source = ifc_plan::source::read(&line.common).ok_or("IFC source is missing.")?;
        let mut ids = Vec::new();
        for element in source.elements {
            if ids_seen
                .insert(element.global_id.to_owned(), element.step_id)
                .is_some_and(|old| old != element.step_id)
            {
                ambiguous.insert(element.global_id.to_owned());
            }
            ids.push(element.global_id.to_owned());
        }
        ids.sort_unstable();
        ids.dedup();
        lines.push((ids, line));
    }
    let eligible = |ids: &[String]| {
        !ids.is_empty()
            && ids
                .iter()
                .all(|id| !id.is_empty() && !ambiguous.contains(id))
    };
    let mut origins = HashMap::<Vec<String>, Vector3>::default();
    for (ids, line) in lines.iter().filter(|(ids, _)| eligible(ids)) {
        let low = min_point(line.start, line.end);
        origins
            .entry(ids.clone())
            .and_modify(|p| *p = min_point(*p, low))
            .or_insert(low);
    }
    let mut groups = HashMap::<Vec<String>, Vec<(String, Endpoints)>>::default();
    for (ids, line) in lines.iter().filter(|(ids, _)| eligible(ids)) {
        groups
            .entry(ids.clone())
            .or_default()
            .push((line.common.layer.clone(), line_points(line, origins[ids])));
    }
    let group_keys: HashMap<_, _> = groups
        .into_iter()
        .map(|(ids, mut shape)| {
            shape.sort_unstable();
            let mut hash = Sha256::new();
            hash.update(domain);
            hash.update(view.project.as_bytes());
            hash.update(view.storey.as_bytes());
            hash.update(view.cut.to_le_bytes());
            hash.update(view.depth.to_le_bytes());
            for id in &ids {
                hash.update(id.as_bytes());
            }
            for (layer, ends) in shape {
                hash.update(layer.as_bytes());
                hash.update([0]);
                hash_points(&mut hash, ends);
            }
            (ids, hash)
        })
        .collect();
    let mut counts = HashMap::new();
    let lines: Vec<_> = lines
        .into_iter()
        .map(|(ids, line)| {
            let key = group_keys.get(&ids).map(|prefix| {
                let mut hash = prefix.clone();
                hash.update(line.common.layer.as_bytes());
                hash.update([0]);
                hash_points(&mut hash, line_points(&line, origins[&ids]));
                let key = handle(hash, 1);
                *counts.entry(key).or_insert(0usize) += 1;
                key
            });
            (key, line)
        })
        .collect();

    let mut doc = Document::new();
    doc.header.insertion_units = 4;
    for warning in model.preparation_warnings.iter().chain(&plan.warnings) {
        doc.notifications.notify(
            document::notification::NotificationType::Warning,
            warning.clone(),
        );
    }
    register_app(&mut doc, ifc_plan::source::APPLICATION);
    for (name, weight) in ifc_plan::LAYERS {
        let mut layer = Layer::new(name);
        layer.handle = doc.allocate_handle();
        layer.line_weight = LineWeight::from_value(weight);
        doc.layers.add(layer).map_err(|e| e.to_string())?;
    }
    let mut assigned = HashSet::new();
    for (index, (key, mut line)) in lines.into_iter().enumerate() {
        let key = key.filter(|key| counts[key] == 1).unwrap_or_else(|| {
            let mut hash = Sha256::new();
            hash.update(model.revision.as_bytes());
            hash.update((index as u64).to_le_bytes());
            handle(hash, 2)
        });
        if !assigned.insert(key) {
            return Err("IFC slice line keys collide.".into());
        }
        let mut tag = line
            .common
            .extended_data
            .get_record(ifc_plan::source::APPLICATION)
            .expect("IFC source was checked")
            .clone();
        tag.add_value(XDataValue::String(format!(
            "{LINE_KEY_PREFIX}{:X}",
            key.value()
        )));
        line.common.extended_data.upsert_record(tag);
        line.common.handle = key;
        doc.add_entity(EntityType::Line(line))
            .map_err(|e| e.to_string())?;
    }
    let stats = document::ReadStats {
        stream_completed: true,
        output_entities: doc.entities().count(),
        ..Default::default()
    };
    Ok(document::ReadOutcome::new(doc, stats))
}
