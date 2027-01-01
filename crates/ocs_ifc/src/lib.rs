pub mod bodies;
pub mod comparison;
pub mod drawing_view;
pub mod hatch;
#[cfg(any(test, feature = "test-hooks"))]
pub mod made_up;
pub mod preview;
pub mod semantics;
#[cfg(test)]
mod comparison_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod upright_tests;
mod prepared_loader;
#[cfg(windows)]
pub mod worker;
mod shared_projection;
pub mod source;

pub mod layers;
pub mod xref;
pub use bim_drawing_ifc::IfcLoadCancellation;
use std::collections::BTreeMap;

pub const CUT_LAYER: &str = "IFC-CUT";
pub const CUT_HATCH_LAYER: &str = "IFC-CUT-HATCH";
pub const PROJECTION_LAYER: &str = "IFC-PROJECTION";
pub const TERRAIN_LAYER: &str = "IFC-TERRAIN";
pub const LAYERS: [(&str, i16); 2] = [(CUT_LAYER, 35), (PROJECTION_LAYER, 13)];
pub const LEGACY_LAYERS: [(&str, i16); 3] = [LAYERS[0], LAYERS[1], (TERRAIN_LAYER, 13)];

#[cfg(all(any(test, feature = "test-hooks"), not(target_arch = "wasm32")))]
pub const TWO_WALLS_FIXTURE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/ifc-xref/two-walls.ifc"
));

#[derive(Clone, Debug, PartialEq)]
pub struct Storey {
    pub id: u32,
    pub global_id: Option<String>,
    pub name: String,
    pub elevation: f64,
}

/// Each cut segment's two ends as (distance along, height), in metres, with
/// its objects' STEP ids.
pub type UprightCut = Vec<([[f64; 2]; 2], Vec<u32>)>;

#[derive(Debug)]
pub struct PlanModel {
    #[cfg(not(target_arch = "wasm32"))]
    prepared: bim_drawing_ifc::PreparedIfc,
    #[cfg(target_arch = "wasm32")]
    prepared: preview::web::Prepared,
    comparison_preparation: bim_drawing::compare::PreparationQualification,
    pub preparation_warnings: Vec<String>,
    anchor: [f64; 3],
    pub storeys: Vec<Storey>,
    pub project_global_id: Option<String>,
    pub revision: String,
    sources: BTreeMap<u32, IfcElement>,
    object_layers: Vec<String>,
}

impl PlanModel {
    /// Distinct CAD layers for all prepared objects, before storey and visibility filtering.
    pub fn object_layers(&self) -> &[String] {
        &self.object_layers
    }

    /// Where the model's local frame sits in its own coordinates, metres:
    /// a point's local coordinates plus this are those its plan lines are
    /// drawn at (in millimetres).
    pub fn anchor(&self) -> [f64; 3] {
        self.anchor
    }

    /// Each object's STEP id, IFC type and box in the local frame (metres),
    /// where it has one.
    pub fn object_boxes(&self) -> impl Iterator<Item = (u32, &str, [[f64; 3]; 2])> + '_ {
        self.prepared
            .objects()
            .iter()
            .filter_map(|o| o.bounds_local_metres.as_ref().map(|b| (o.step_id, o.ifc_type.as_str(), [b.min_metres, b.max_metres])))
    }

    /// The cut of the upright plane through `origin` (local metres) along
    /// `right`: each segment as (distance along, height in the IFC's own
    /// frame) at both ends, in metres, with its objects' STEP ids.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn upright_cut(&self, origin: [f64; 2], right: [f64; 2]) -> Result<UprightCut, String> {
        shared_projection::upright_cut(self, origin, right)
    }

    /// The web build has no upright cut: the file is named as not read.
    #[cfg(target_arch = "wasm32")]
    pub fn upright_cut(&self, _origin: [f64; 2], _right: [f64; 2]) -> Result<UprightCut, String> {
        Err("not on the web".into())
    }

    pub fn source_revision(&self) -> &str {
        self.prepared.source_revision()
    }

    pub fn geometry_quality(&self) -> &bim_drawing_ifc::IfcGeometryQuality {
        self.prepared.geometry_quality()
    }
    pub fn ambiguous_global_ids(&self) -> impl Iterator<Item = &str> {
        self.prepared.ambiguous_global_ids()
    }
}

#[derive(Clone, Debug)]
pub struct CadPlan {
    pub entities: Vec<document::EntityType>,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
struct IfcElement {
    global_id: Option<String>,
    ifc_type: String,
}

pub fn load_model(bytes: &[u8]) -> Result<PlanModel, String> {
    load_model_for_source(bytes, "ocs-ifc-input")
}

pub fn load_model_for_source(bytes: &[u8], source: &str) -> Result<PlanModel, String> {
    prepared_loader::load(bytes, source, prepared_loader::Mode::Basic)
}

/// Prepare an IFC XREF with scoped diagnostics and optional source feature evidence.
pub fn load_model_for_xref(bytes: &[u8], source: &str) -> Result<PlanModel, String> {
    prepared_loader::load(bytes, source, prepared_loader::Mode::Continuity(None))
}

/// Prepare the same model for either import route, scoped to a live dialog.
pub fn load_model_for_dialog(
    bytes: &[u8],
    source: &str,
    cancel: &IfcLoadCancellation,
) -> Result<PlanModel, String> {
    prepared_loader::load(bytes, source, prepared_loader::Mode::Continuity(Some(cancel)))
}

pub fn source_basename(path: &str) -> &str {
    std::path::Path::new(path)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or(path)
}

#[derive(Debug)]
struct PlanLine {
    start: [f64; 3],
    end: [f64; 3],
    layer: &'static str,
    sources: Vec<u32>,
}

/// Convert the selected height range into editable millimetre CAD lines.
pub fn entities(
    model: &PlanModel,
    file: &str,
    cut_elevation: f64,
    depth: f64,
) -> Result<Vec<document::EntityType>, String> {
    entities_with_profile(
        model,
        file,
        cut_elevation,
        depth,
        bim_drawing::input::ProjectionProfile::Current,
    )
}

/// Version-bound projection for persisted IFC references.
pub fn entities_with_profile(
    model: &PlanModel,
    file: &str,
    cut_elevation: f64,
    depth: f64,
    profile: bim_drawing::input::ProjectionProfile,
) -> Result<Vec<document::EntityType>, String> {
    cad_plan_with_profile(model, file, cut_elevation, depth, profile).map(|p| p.entities)
}

pub fn cad_plan(model: &PlanModel, file: &str, cut: f64, depth: f64) -> Result<CadPlan, String> {
    cad_plan_with_profile(
        model,
        file,
        cut,
        depth,
        bim_drawing::input::ProjectionProfile::Current,
    )
}

pub fn cad_plan_with_profile(
    model: &PlanModel,
    file: &str,
    cut_elevation: f64,
    depth: f64,
    profile: bim_drawing::input::ProjectionProfile,
) -> Result<CadPlan, String> {
    materialize_plan(model, file, cut_elevation, depth, profile, false).map(|p| p.0)
}

fn materialize_plan(
    model: &PlanModel,
    file: &str,
    cut_elevation: f64,
    depth: f64,
    profile: bim_drawing::input::ProjectionProfile,
    retain_comparison: bool,
) -> Result<(CadPlan, Option<shared_projection::MaterializationEvidence>), String> {
    materialize_with_preview(model, file, cut_elevation, depth, profile, retain_comparison, None)
}

pub(crate) fn materialize_with_preview(
    model: &PlanModel,
    file: &str,
    cut_elevation: f64,
    depth: f64,
    profile: bim_drawing::input::ProjectionProfile,
    retain_comparison: bool,
    preview: Option<std::sync::Arc<preview::Full>>,
) -> Result<(CadPlan, Option<shared_projection::MaterializationEvidence>), String> {
    let high = (cut_elevation - model.anchor[2]) as f32;
    let low = (cut_elevation - model.anchor[2] - depth) as f32;
    if !high.is_finite() || !low.is_finite() || low >= high {
        return Err("The cut height and viewing depth fall outside the supported range.".into());
    }
    let geometry = if let Some(full) = preview {
        if profile != bim_drawing::input::ProjectionProfile::Current {
            return Err("A preview cannot replace a historical projection.".into());
        }
        full.into_geometry(model, cut_elevation, depth)?
    } else if retain_comparison {
        shared_projection::drawing_lines_for_comparison(model, cut_elevation, depth, profile)?
    } else {
        shared_projection::drawing_lines_with_profile(model, cut_elevation, depth, profile)?
    };
    // Frozen keys and comparison snapshots retain their original presentation.
    // New editable plans use the actual cut/projection role for every class.
    let keep_site_layer =
        retain_comparison || profile != bim_drawing::input::ProjectionProfile::Current;
    let entities = materialize_lines(
        geometry.lines, file, &model.revision, model.project_global_id.as_deref(),
        &model.sources, keep_site_layer,
    )?;
    Ok((
        CadPlan {
            entities,
            warnings: geometry.warnings,
        },
        geometry.evidence,
    ))
}

// Keep restored and newly projected LINE metadata on exactly the same path.
fn materialize_lines(
    lines: Vec<PlanLine>,
    file: &str,
    revision: &str,
    project: Option<&str>,
    sources: &BTreeMap<u32, IfcElement>,
    keep_site_layer: bool,
) -> Result<Vec<document::EntityType>, String> {
    use document::entities::Line;
    use document::types::Vector3;
    use document::xdata::{ExtendedDataRecord, XDataValue};

    let point = |p: [f64; 3]| Vector3::new(p[0], p[1], p[2]);
    let file = &file[..file.floor_char_boundary(250)];
    let entities = lines
        .into_iter()
        .map(|segment| {
            let mut line = Line::from_points(point(segment.start), point(segment.end));
            let mut terrain_only = keep_site_layer;
            let mut data = ExtendedDataRecord::new(source::APPLICATION);
            for value in [
                "v1".to_owned(),
                format!("file={file}"),
                format!("sha256={}", revision),
                format!(
                    "project={}",
                    project.unwrap_or("")
                ),
            ] {
                data.add_value(XDataValue::String(value));
            }
            let mut bytes = file.len() + 256;
            for id in segment.sources {
                let source = sources
                    .get(&id)
                    .ok_or("Unknown IFC source element.")?;
                terrain_only &= source.ifc_type == "IFCSITE";
                let value = format!(
                    "ifc={id}|{}|{}",
                    source.ifc_type,
                    source.global_id.as_deref().unwrap_or("")
                );
                bytes += value.len() + 4;
                if value.len() > 255 || bytes > 16_000 {
                    return Err(
                        "A line has more IFC source data than DWG/DXF XDATA can store.".to_owned(),
                    );
                }
                data.add_value(XDataValue::String(value));
            }
            // A coincident building line remains visible if the terrain layer is hidden.
            line.common.layer = if terrain_only {
                TERRAIN_LAYER
            } else {
                segment.layer
            }
            .into();
            line.common.extended_data.add_record(data);
            Ok(document::EntityType::Line(line))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(entities)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coincident_geometry_retains_both_ifc_sources() {
        let text = std::str::from_utf8(TWO_WALLS_FIXTURE).unwrap().replace(
            "IFCCARTESIANPOINT((6.,0.,0.))",
            "IFCCARTESIANPOINT((0.,0.,0.))",
        );
        let model = load_model(text.as_bytes()).unwrap();
        let lines = entities(&model, "wall.ifc", 1.0, 1.5).unwrap();
        let cut = lines
            .iter()
            .find(|line| line.common().layer == CUT_LAYER)
            .unwrap();
        let provenance = source::read(cut.common()).unwrap();
        assert_eq!(provenance.file, Some("wall.ifc"));
        assert_eq!(
            provenance
                .elements
                .iter()
                .map(|e| e.step_id)
                .collect::<Vec<_>>(),
            [40, 41]
        );
    }

    #[test]
    fn incomplete_step_is_rejected_before_projection() {
        let text = std::str::from_utf8(TWO_WALLS_FIXTURE)
            .unwrap()
            .replace("END-ISO-10303-21;", "");
        assert!(load_model(text.as_bytes())
            .unwrap_err()
            .contains("ifc.invalid_step"));
    }

    #[test]
    fn no_building_geometry_is_rejected_at_load() {
        let text = std::str::from_utf8(TWO_WALLS_FIXTURE)
            .unwrap()
            .lines()
            .filter(|line| {
                !["#40=", "#41=", "#42="]
                    .iter()
                    .any(|id| line.starts_with(id))
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(load_model(text.as_bytes())
            .unwrap_err()
            .contains("no usable building geometry"));
    }
}
