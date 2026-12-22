//! The browser owns metadata. Only the worker holds tessellated geometry.
//! Transfer geometry proofs once, on demand, before the first tracked insertion.
use super::{PlanIndex, PlanModel, Reply};
use bim_drawing::compare::{FeatureEvidenceSet, GeometryFeatureClass, ObjectFeatureEvidence};
use bim_drawing::output::{Identity, ObjectKey, PersistentId};
use bim_drawing_ifc::{IfcGeometryQuality, IfcObjectMetadata, IfcStorey, PreparedIfc};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Serialize, Deserialize)]
pub struct Catalog {
    revision: String,
    anchor: [f64; 3],
    project: Option<String>,
    storeys: Vec<IfcStorey>,
    objects: Vec<IfcObjectMetadata>,
    quality: IfcGeometryQuality,
    ambiguous: Vec<String>,
    #[serde(skip)]
    features: OnceLock<Vec<Feature>>,
}

impl From<&PreparedIfc> for Catalog {
    fn from(p: &PreparedIfc) -> Self {
        let q = p.geometry_quality();
        Self {
            revision: p.source_revision().into(),
            anchor: p.frame_origin_metres(),
            project: p.project_global_id().map(String::from),
            storeys: p.storeys().to_vec(),
            objects: p.objects().to_vec(),
            ambiguous: p.ambiguous_global_ids().map(String::from).collect(),
            quality: IfcGeometryQuality {
                unlocalized: q.unlocalized,
                affected_step_ids: q.affected_step_ids.clone(),
            },
            features: OnceLock::new(),
        }
    }
}
#[derive(Debug)]
pub(crate) enum Prepared {
    Local(Box<PreparedIfc>),
    Remote(Box<Catalog>),
}

impl Prepared {
    pub(crate) fn local(&self) -> Result<&PreparedIfc, String> {
        match self {
            Self::Local(p) => Ok(p),
            Self::Remote(_) => Err("This IFC projection must run in its original worker".into()),
        }
    }
    pub(crate) fn preview_index(&self) -> Result<PlanIndex, bim_drawing::preview::Unavailable> {
        self.local()
            .map_err(|_| bim_drawing::preview::Unavailable::InvalidInput)?
            .preview_index()
    }
    pub(crate) fn source_revision(&self) -> &str {
        match self {
            Self::Local(p) => p.source_revision(),
            Self::Remote(c) => &c.revision,
        }
    }
    pub(crate) fn frame_origin_metres(&self) -> [f64; 3] {
        match self {
            Self::Local(p) => p.frame_origin_metres(),
            Self::Remote(c) => c.anchor,
        }
    }
    pub(crate) fn storeys(&self) -> &[IfcStorey] {
        match self {
            Self::Local(p) => p.storeys(),
            Self::Remote(c) => &c.storeys,
        }
    }
    pub(crate) fn objects(&self) -> &[IfcObjectMetadata] {
        match self {
            Self::Local(p) => p.objects(),
            Self::Remote(c) => &c.objects,
        }
    }
    pub(crate) fn geometry_quality(&self) -> &IfcGeometryQuality {
        match self {
            Self::Local(p) => p.geometry_quality(),
            Self::Remote(c) => &c.quality,
        }
    }
    pub(crate) fn project_global_id(&self) -> Option<&str> {
        match self {
            Self::Local(p) => p.project_global_id(),
            Self::Remote(c) => c.project.as_deref(),
        }
    }
    pub(crate) fn ambiguous_global_ids(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        match self {
            Self::Local(p) => Box::new(p.ambiguous_global_ids()),
            Self::Remote(c) => Box::new(c.ambiguous.iter().map(String::as_str)),
        }
    }
    pub(crate) fn evidence(
        &self,
        result: PersistentId,
        source: PersistentId,
    ) -> Result<FeatureEvidenceSet, String> {
        let Self::Remote(c) = self else {
            return Ok(self.local()?.feature_evidence(result, source));
        };
        let objects = c
            .features
            .get()
            .ok_or("Missing IFC source proofs")?
            .iter()
            .map(|f| ObjectFeatureEvidence {
                object: ObjectKey {
                    source: source.clone(),
                    identity: f.identity.clone(),
                },
                bounds_metres: f.bounds,
                source_orientation: f.orientation,
                normalized_shape_digest: f.digest,
                class: f
                    .outward
                    .map_or(GeometryFeatureClass::EvaluatedMesh, |outward| {
                        GeometryFeatureClass::CompleteAxisAlignedBox { outward }
                    }),
            })
            .collect();
        Ok(FeatureEvidenceSet::new(result, objects))
    }
}

// Result and source scope are assigned by the host at insertion. Never
// persist transport-local IDs or use the object order for correspondence.
#[derive(Debug, Serialize, Deserialize)]
pub struct Feature {
    identity: Identity,
    bounds: [[f64; 3]; 2],
    orientation: [[f64; 3]; 3],
    digest: [u8; 32],
    outward: Option<bool>,
}
pub(super) fn export(model: &PlanModel) -> Result<Reply, String> {
    let id = PersistentId {
        scheme: "worker".into(),
        value: model.source_revision().into(),
    };
    let proofs = model.prepared.local()?.feature_evidence(id.clone(), id);
    Ok(Reply::Features(
        model.source_revision().into(),
        proofs
            .objects
            .into_iter()
            .map(|f| Feature {
                identity: f.object.identity,
                bounds: f.bounds_metres,
                orientation: f.source_orientation,
                digest: f.normalized_shape_digest,
                outward: match f.class {
                    GeometryFeatureClass::EvaluatedMesh => None,
                    GeometryFeatureClass::CompleteAxisAlignedBox { outward } => Some(outward),
                },
            })
            .collect(),
    ))
}
pub fn needs_features(model: &PlanModel) -> bool {
    matches!(&model.prepared,Prepared::Remote(c) if c.features.get().is_none())
}
pub fn accept_features(model: &PlanModel, reply: Reply) -> Result<(), String> {
    if let (Prepared::Remote(c), Reply::Features(revision, features)) = (&model.prepared, reply) {
        if c.revision == revision {
            return c
                .features
                .set(features)
                .map_err(|_| "Duplicate IFC source proofs".to_string());
        }
    }
    Err("IFC source proofs do not match the model".into())
}
