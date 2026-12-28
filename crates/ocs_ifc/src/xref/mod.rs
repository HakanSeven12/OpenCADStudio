//! The document side of IFC external references: the saved view, the frozen
//! and the tracked line recipes, the comparison snapshots kept in the drawing
//! and the staging of a reload. It needs the document library alone; finding
//! files, merging a read into a drawing and the reload cache are `ocs_io`'s.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::PlanModel;
use bim_drawing::input::ProjectionProfile;
use document::{
    objects::{AssociativeData, ObjectType},
    tables::AppId,
    xdata::XDataValue,
    Document, EntityType, Handle,
};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::path::Path;

pub mod continuity;
pub mod legacy;
pub mod reload_policy;
mod view;
pub use view::View;

pub const VIEW_APP: &str = "OPENAEC_IFC_XREF";
const LINE_KEY_PREFIX: &str = "xref-key=";
pub const METHOD_CHOICE_REQUIRED: &str = "Choose an IFC drawing method in External References before reloading. The existing drawing is unchanged.";

pub fn is_ifc(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ifc"))
}

pub fn ensure_app(doc: &mut Document) {
    register_app(doc, VIEW_APP);
}

pub fn register_app(doc: &mut Document, name: &str) {
    if doc.app_ids.get(name).is_none() {
        let mut app = AppId::new(name);
        app.handle = doc.allocate_handle();
        let _ = doc.app_ids.add(app);
    }
}

/// Every IFC block is dispatched explicitly, including invalid or missing view metadata.
pub fn view_requests(doc: &Document) -> HashMap<Handle, Result<View, String>> {
    let mut requests: HashMap<_, _> = doc
        .block_records
        .iter()
        .filter(|b| (b.flags.is_xref || b.flags.is_xref_overlay) && is_ifc(Path::new(&b.xref_path)))
        .map(|b| {
            (
                b.handle,
                Err("Missing IFC projection profile metadata.".into()),
            )
        })
        .collect();
    let mut seen = HashSet::default();
    for entity in doc.entities() {
        let EntityType::Insert(insert) = entity else {
            continue;
        };
        let Some(block) = doc.block_records.get(&insert.block_name) else {
            continue;
        };
        let Some(request) = requests.get_mut(&block.handle) else {
            continue;
        };
        let next = View::from_insert(insert)
            .ok_or_else(|| "Unsupported or invalid IFC projection profile metadata.".to_owned());
        if seen.insert(block.handle) {
            *request = next;
        } else if request.is_ok() && next.as_ref().ok() != request.as_ref().ok() {
            *request =
                Err("Conflicting IFC projection profile metadata for the same reference.".into());
        }
    }
    requests
}

pub fn views(doc: &Document) -> HashMap<Handle, View> {
    view_requests(doc)
        .into_iter()
        .filter_map(|(id, view)| view.ok().map(|v| (id, v)))
        .collect()
}

pub fn generate(model: &PlanModel, path: &Path, view: &View) -> Result<document::ReadOutcome, String> {
    // The frozen route must never silently discard tracked metadata. The
    // snapshot-aware reload path handles it separately before this function.
    if view.token.is_some() {
        return Err("Tracked IFC XREF requires validated snapshot reconciliation".into());
    }
    legacy::generate(
        model,
        path,
        &legacy::LegacyRecipe {
            project: view.project.clone(),
            storey: view.storey.clone(),
            cut: view.cut,
            absolute_cut: view.elevation(model)?,
            depth: view.depth,
            profile: view.profile,
        },
    )
}

pub fn source_keys(doc: &Document, block: Handle) -> Option<HashMap<Handle, Handle>> {
    doc.block_records
        .iter()
        .find(|br| br.handle == block && is_ifc(Path::new(&br.xref_path)))?;
    Some(
        doc.entities()
            .filter(|e| e.common().owner_handle == block)
            .filter_map(|e| {
                let common = e.common();
                let data = common
                    .extended_data
                    .get_record(crate::source::APPLICATION)?;
                let key = data.values.iter().find_map(|value| match value {
                    XDataValue::String(value) => value.strip_prefix(LINE_KEY_PREFIX),
                    _ => None,
                })?;
                Some((
                    common.handle,
                    Handle::new(u64::from_str_radix(key, 16).ok()?),
                ))
            })
            .collect(),
    )
}

/// The references of `dimension` (or of every dimension) that point into an
/// IFC XREF (of `block`, or of any) by a path: the ones reported unresolved.
pub fn unresolved_slots(
    doc: &Document,
    dimension: Option<Handle>,
    block: Option<Handle>,
) -> std::collections::BTreeSet<(Handle, usize)> {
    let inserts: HashSet<_> = doc
        .entities()
        .filter_map(|e| {
            let EntityType::Insert(i) = e else {
                return None;
            };
            let b = doc.block_records.get(&i.block_name)?;
            (block.is_none_or(|h| h == b.handle)
                && is_ifc(Path::new(&b.xref_path))
                && View::from_insert(i).is_some())
            .then_some(i.common.handle)
        })
        .collect();
    let mut slots = std::collections::BTreeSet::new();
    for object in doc.objects.values() {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(a) = &object.data else {
            continue;
        };
        if dimension.is_some_and(|h| h != a.dimension) {
            continue;
        }
        for (slot, refs) in a.references.iter().enumerate() {
            if refs.iter().any(|r| {
                (!r.xref_paths.is_empty() && r.xrefs.last().is_some_and(|h| inserts.contains(h)))
                    || (!r.intersection_xref_paths.is_empty()
                        && r.intersection_objects
                            .last()
                            .is_some_and(|h| inserts.contains(h)))
            }) {
                slots.insert((a.dimension, slot));
            }
        }
    }
    slots
}
pub fn unresolved(doc: &Document, dimension: Option<Handle>, block: Option<Handle>) -> usize {
    unresolved_slots(doc, dimension, block).len()
}
/// Distinct surviving CAD dimensions, for ordinary selection and DIMREASSOCIATE.
pub fn unresolved_dimensions(doc: &Document, block: Option<Handle>) -> Vec<Handle> {
    unresolved_slots(doc, None, block)
        .into_iter()
        .map(|(h, _)| h)
        .filter(|h| matches!(doc.get_entity(*h), Some(EntityType::Dimension(_))))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn fresh_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
pub fn tracked_view(
    model: &PlanModel,
    storey: usize,
    cut: f64,
    depth: f64,
) -> Result<View, String> {
    let mut view = View::new(model, storey, cut, depth)?
        .tracked(ProjectionProfile::Current, &fresh_token()?)?;
    view.layers = crate::layers::LayerMode::Standard;
    Ok(view)
}
